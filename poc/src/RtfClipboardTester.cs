using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;
using Microsoft.Win32;

namespace TManualRtfTest
{
    internal class ClipFormatBlob
    {
        public uint FormatId;
        public string FormatName;
        public byte[] RawBytes;
        public bool IsMemoryBacked;
    }

    internal static class NativeClipboard
    {
        [DllImport("user32.dll", SetLastError = true)]
        private static extern bool OpenClipboard(IntPtr hWndNewOwner);

        [DllImport("user32.dll", SetLastError = true)]
        private static extern bool CloseClipboard();

        [DllImport("user32.dll", SetLastError = true)]
        private static extern bool EmptyClipboard();

        [DllImport("user32.dll")]
        private static extern uint EnumClipboardFormats(uint format);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetClipboardFormatName(uint format, StringBuilder lpszFormatName, int cchMaxCount);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern uint RegisterClipboardFormat(string lpszFormat);

        [DllImport("user32.dll")]
        private static extern IntPtr GetClipboardData(uint uFormat);

        [DllImport("user32.dll", SetLastError = true)]
        private static extern IntPtr SetClipboardData(uint uFormat, IntPtr hMem);

        [DllImport("kernel32.dll")]
        private static extern IntPtr GlobalLock(IntPtr hMem);

        [DllImport("kernel32.dll")]
        private static extern bool GlobalUnlock(IntPtr hMem);

        [DllImport("kernel32.dll")]
        private static extern UIntPtr GlobalSize(IntPtr hMem);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern IntPtr GlobalAlloc(uint uFlags, UIntPtr dwBytes);

        [DllImport("kernel32.dll")]
        private static extern IntPtr GlobalFree(IntPtr hMem);

        private const uint GMEM_MOVEABLE = 0x0002;
        public const uint CF_TEXT = 1;
        public const uint CF_UNICODETEXT = 13;

        private static bool IsSafeHGlobalFormat(uint fmt)
        {
            // Standard HGLOBAL memory formats + all registered formats (>= 0xC000)
            // Skip GDI handles like CF_BITMAP(2), CF_METAFILEPICT(3), CF_PALETTE(9), CF_ENHMETAFILE(14)
            if (fmt >= 0xC000) return true;
            return fmt == 1 || fmt == 7 || fmt == 8 || fmt == 13 || fmt == 16 || fmt == 17;
        }

        public static string GetFormatName(uint fmt)
        {
            if (fmt == 1) return "CF_TEXT";
            if (fmt == 2) return "CF_BITMAP (GDI)";
            if (fmt == 3) return "CF_METAFILEPICT (GDI)";
            if (fmt == 7) return "CF_OEMTEXT";
            if (fmt == 8) return "CF_DIB";
            if (fmt == 9) return "CF_PALETTE (GDI)";
            if (fmt == 13) return "CF_UNICODETEXT";
            if (fmt == 14) return "CF_ENHMETAFILE (GDI)";
            if (fmt == 15) return "CF_HDROP";
            if (fmt == 16) return "CF_LOCALE";
            if (fmt == 17) return "CF_DIBV5";

            StringBuilder sb = new StringBuilder(256);
            int len = GetClipboardFormatName(fmt, sb, sb.Capacity);
            if (len > 0) return sb.ToString();
            return "Format_" + fmt;
        }

        public static List<ClipFormatBlob> CaptureAll(IntPtr ownerHwnd)
        {
            List<ClipFormatBlob> list = new List<ClipFormatBlob>();
            if (!OpenClipboard(ownerHwnd))
            {
                throw new InvalidOperationException("无法打开剪贴板 (Win32 Error=" + Marshal.GetLastWin32Error() + ")");
            }
            try
            {
                uint fmt = 0;
                while ((fmt = EnumClipboardFormats(fmt)) != 0)
                {
                    ClipFormatBlob blob = new ClipFormatBlob();
                    blob.FormatId = fmt;
                    blob.FormatName = GetFormatName(fmt);
                    blob.IsMemoryBacked = IsSafeHGlobalFormat(fmt);

                    if (blob.IsMemoryBacked)
                    {
                        IntPtr hData = GetClipboardData(fmt);
                        if (hData != IntPtr.Zero)
                        {
                            ulong size = GlobalSize(hData).ToUInt64();
                            if (size > 0 && size < 200UL * 1024UL * 1024UL)
                            {
                                IntPtr ptr = GlobalLock(hData);
                                if (ptr != IntPtr.Zero)
                                {
                                    try
                                    {
                                        byte[] bytes = new byte[(int)size];
                                        Marshal.Copy(ptr, bytes, 0, bytes.Length);
                                        blob.RawBytes = bytes;
                                    }
                                    finally
                                    {
                                        GlobalUnlock(hData);
                                    }
                                }
                            }
                        }
                    }
                    list.Add(blob);
                }
            }
            finally
            {
                CloseClipboard();
            }
            return list;
        }

        public static void WriteFormats(IntPtr ownerHwnd, List<KeyValuePair<uint, byte[]>> payloads)
        {
            if (!OpenClipboard(ownerHwnd))
            {
                throw new InvalidOperationException("无法打开剪贴板写入 (Win32 Error=" + Marshal.GetLastWin32Error() + ")");
            }
            try
            {
                EmptyClipboard();
                foreach (KeyValuePair<uint, byte[]> kv in payloads)
                {
                    if (kv.Value == null || kv.Value.Length == 0) continue;
                    IntPtr hGlobal = GlobalAlloc(GMEM_MOVEABLE, (UIntPtr)kv.Value.Length);
                    if (hGlobal == IntPtr.Zero) continue;
                    IntPtr ptr = GlobalLock(hGlobal);
                    if (ptr == IntPtr.Zero)
                    {
                        GlobalFree(hGlobal);
                        continue;
                    }
                    try
                    {
                        Marshal.Copy(kv.Value, 0, ptr, kv.Value.Length);
                    }
                    finally
                    {
                        GlobalUnlock(hGlobal);
                    }
                    if (SetClipboardData(kv.Key, hGlobal) == IntPtr.Zero)
                    {
                        GlobalFree(hGlobal);
                    }
                }
            }
            finally
            {
                CloseClipboard();
            }
        }
    }

    internal struct RtfCharAtom
    {
        public char Ch;
        public int StartOffset;
        public int EndOffset;
        public bool InShapeText;
    }

    internal class RtfAnalysisResult
    {
        public int RawLength;
        public bool HasTables;
        public bool HasFloatingTables;
        public bool HasGroupShapes;
        public bool HasShapes;
        public bool HasShapeText;
        public bool HasPictures;
        public int AnsiCodePage;
        public string DecodedBodyText;
        public string DecodedShapeText;
        public List<RtfCharAtom> Atoms;
    }

    internal static class RtfEngine
    {
        private static readonly HashSet<string> SkipDestinations = new HashSet<string>(StringComparer.Ordinal)
        {
            "fonttbl", "colortbl", "stylesheet", "info", "pict", "object",
            "listtable", "listoverridetable", "revtbl", "rsidtbl", "generator",
            "xmlnstbl", "mmathPr", "themedata", "colorschememapping", "latentstyles",
            "datastore", "datafield", "fldinst", "bkmkstart", "bkmkend", "pnseclvl",
            "header", "footer", "headerl", "headerr", "headerf", "footerl", "footerr", "footerf",
            "shppict", "nonshppict", "sp", "sn", "sv", "objdata", "objclass", "objalias"
        };

        private static readonly HashSet<string> BreakWords = new HashSet<string>(StringComparer.Ordinal)
        {
            "par", "line", "row", "cell", "nestcell", "nestrow", "tab", "page", "sect"
        };

        private class GroupState
        {
            public int UcCount;
            public bool Skip;
            public bool InShapeText;
        }

        public static byte[] TrimTrailingNulls(byte[] raw)
        {
            if (raw == null) return new byte[0];
            int len = raw.Length;
            while (len > 0 && raw[len - 1] == 0) len--;
            if (len == raw.Length) return raw;
            byte[] res = new byte[len];
            Buffer.BlockCopy(raw, 0, res, 0, len);
            return res;
        }

        public static byte[] EnsureNullTerminated(byte[] raw)
        {
            if (raw == null) return new byte[] { 0 };
            if (raw.Length > 0 && raw[raw.Length - 1] == 0) return raw;
            byte[] res = new byte[raw.Length + 1];
            Buffer.BlockCopy(raw, 0, res, 0, raw.Length);
            res[raw.Length] = 0;
            return res;
        }

        public static RtfAnalysisResult Analyze(byte[] rtfRawBytes)
        {
            byte[] clean = TrimTrailingNulls(rtfRawBytes);
            string rtf = Encoding.ASCII.GetString(clean);

            RtfAnalysisResult res = new RtfAnalysisResult();
            res.RawLength = clean.Length;
            res.HasTables = rtf.IndexOf("\\trowd", StringComparison.Ordinal) >= 0;
            res.HasFloatingTables = rtf.IndexOf("\\tpvpara", StringComparison.Ordinal) >= 0 ||
                                    rtf.IndexOf("\\tphcol", StringComparison.Ordinal) >= 0 ||
                                    rtf.IndexOf("\\tphmrg", StringComparison.Ordinal) >= 0 ||
                                    rtf.IndexOf("\\tpvmrg", StringComparison.Ordinal) >= 0;
            res.HasGroupShapes = rtf.IndexOf("\\shpgrp", StringComparison.Ordinal) >= 0;
            res.HasShapes = rtf.IndexOf("\\shp", StringComparison.Ordinal) >= 0;
            res.HasShapeText = rtf.IndexOf("\\shptxt", StringComparison.Ordinal) >= 0;
            res.HasPictures = rtf.IndexOf("\\pict", StringComparison.Ordinal) >= 0 ||
                              rtf.IndexOf("\\pngblip", StringComparison.Ordinal) >= 0 ||
                              rtf.IndexOf("\\jpegblip", StringComparison.Ordinal) >= 0 ||
                              rtf.IndexOf("\\emfblip", StringComparison.Ordinal) >= 0 ||
                              rtf.IndexOf("\\wmetafile", StringComparison.Ordinal) >= 0;
            res.AnsiCodePage = DetectCodePage(rtf);

            Encoding ansiEnc = GetSafeEncoding(res.AnsiCodePage);
            List<RtfCharAtom> atoms = ParseAtoms(rtf, ansiEnc);
            res.Atoms = atoms;

            StringBuilder bodySb = new StringBuilder();
            StringBuilder shapeSb = new StringBuilder();
            foreach (RtfCharAtom a in atoms)
            {
                if (a.InShapeText) shapeSb.Append(a.Ch);
                else bodySb.Append(a.Ch);
            }
            res.DecodedBodyText = bodySb.ToString();
            res.DecodedShapeText = shapeSb.ToString();
            return res;
        }

        private static int DetectCodePage(string rtf)
        {
            int idx = rtf.IndexOf("\\ansicpg", StringComparison.Ordinal);
            if (idx >= 0)
            {
                int p = idx + 8;
                int start = p;
                while (p < rtf.Length && char.IsDigit(rtf[p])) p++;
                int cp;
                if (p > start && int.TryParse(rtf.Substring(start, p - start), out cp))
                    return cp;
            }
            return 936; // Default GBK for Chinese Windows/WPS
        }

        private static Encoding GetSafeEncoding(int codePage)
        {
            try { return Encoding.GetEncoding(codePage); }
            catch { return Encoding.GetEncoding(936); }
        }

        private static List<RtfCharAtom> ParseAtoms(string rtf, Encoding ansiEnc)
        {
            List<RtfCharAtom> atoms = new List<RtfCharAtom>();
            Stack<GroupState> stack = new Stack<GroupState>();
            GroupState cur = new GroupState { UcCount = 1, Skip = false, InShapeText = false };
            int i = 0;
            int n = rtf.Length;
            bool ignorableNext = false;

            while (i < n)
            {
                char c = rtf[i];
                if (c == '{')
                {
                    stack.Push(cur);
                    cur = new GroupState
                    {
                        UcCount = cur.UcCount,
                        Skip = cur.Skip,
                        InShapeText = cur.InShapeText
                    };
                    ignorableNext = false;
                    i++;
                    continue;
                }
                if (c == '}')
                {
                    if (stack.Count > 0) cur = stack.Pop();
                    ignorableNext = false;
                    i++;
                    continue;
                }
                if (c == '\r' || c == '\n')
                {
                    i++;
                    continue;
                }

                if (c == '\\')
                {
                    int tokStart = i;
                    i++;
                    if (i >= n) break;
                    char next = rtf[i];

                    // Escaped literals \\ \{ \}
                    if (next == '\\' || next == '{' || next == '}')
                    {
                        i++;
                        if (!cur.Skip)
                        {
                            atoms.Add(new RtfCharAtom { Ch = next, StartOffset = tokStart, EndOffset = i, InShapeText = cur.InShapeText });
                        }
                        ignorableNext = false;
                        continue;
                    }

                    // Ignorable destination marker \*
                    if (next == '*')
                    {
                        ignorableNext = true;
                        i++;
                        continue;
                    }

                    // Non-breaking space \~ or hyphen \_ or \-
                    if (next == '~' || next == '_' || next == '-')
                    {
                        i++;
                        if (!cur.Skip)
                        {
                            char lit = next == '~' ? ' ' : '-';
                            atoms.Add(new RtfCharAtom { Ch = lit, StartOffset = tokStart, EndOffset = i, InShapeText = cur.InShapeText });
                        }
                        ignorableNext = false;
                        continue;
                    }

                    // Hex escape \'xx (may be double-byte GBK \'xx\'yy)
                    if (next == '\'')
                    {
                        if (i + 2 < n)
                        {
                            byte b1;
                            if (TryParseHexByte(rtf, i + 1, out b1))
                            {
                                i += 3;
                                if (!cur.Skip)
                                {
                                    // Check if lead byte of DBCS (GBK >= 0x81) and followed by another \'yy
                                    if (b1 >= 0x81 && i + 3 < n && rtf[i] == '\\' && rtf[i + 1] == '\'')
                                    {
                                        byte b2;
                                        if (TryParseHexByte(rtf, i + 2, out b2))
                                        {
                                            i += 4;
                                            string decoded = ansiEnc.GetString(new byte[] { b1, b2 });
                                            if (decoded.Length > 0)
                                            {
                                                atoms.Add(new RtfCharAtom { Ch = decoded[0], StartOffset = tokStart, EndOffset = i, InShapeText = cur.InShapeText });
                                            }
                                            ignorableNext = false;
                                            continue;
                                        }
                                    }
                                    string single = ansiEnc.GetString(new byte[] { b1 });
                                    if (single.Length > 0)
                                    {
                                        atoms.Add(new RtfCharAtom { Ch = single[0], StartOffset = tokStart, EndOffset = i, InShapeText = cur.InShapeText });
                                    }
                                }
                                ignorableNext = false;
                                continue;
                            }
                        }
                        i++;
                        ignorableNext = false;
                        continue;
                    }

                    // Control word \word[param][space]
                    if ((next >= 'a' && next <= 'z') || (next >= 'A' && next <= 'Z'))
                    {
                        int wStart = i;
                        while (i < n && ((rtf[i] >= 'a' && rtf[i] <= 'z') || (rtf[i] >= 'A' && rtf[i] <= 'Z'))) i++;
                        string word = rtf.Substring(wStart, i - wStart);

                        bool hasParam = false;
                        int param = 0;
                        int pStart = i;
                        if (i < n && (rtf[i] == '-' || char.IsDigit(rtf[i])))
                        {
                            if (rtf[i] == '-') i++;
                            while (i < n && char.IsDigit(rtf[i])) i++;
                            hasParam = int.TryParse(rtf.Substring(pStart, i - pStart), out param);
                        }
                        if (i < n && rtf[i] == ' ') i++; // consume single delimiter space

                        if (word == "bin" && hasParam && param > 0)
                        {
                            i = Math.Min(n, i + param);
                            ignorableNext = false;
                            continue;
                        }

                        if (word == "shptxt")
                        {
                            cur.InShapeText = true;
                            cur.Skip = false;
                            ignorableNext = false;
                            continue;
                        }

                        if (ignorableNext)
                        {
                            // Keep visible inside shpinst / shp / shpgrp even if marked \*
                            if (word != "shpinst" && word != "shptxt")
                            {
                                cur.Skip = true;
                            }
                            ignorableNext = false;
                            continue;
                        }

                        if (SkipDestinations.Contains(word))
                        {
                            cur.Skip = true;
                            continue;
                        }

                        if (word == "uc" && hasParam && param >= 0)
                        {
                            cur.UcCount = param;
                            continue;
                        }

                        if (word == "u" && hasParam)
                        {
                            char uch = (char)(ushort)(short)param;
                            // Skip UcCount fallback ANSI chars right after \uN
                            int skipBytes = cur.UcCount;
                            while (skipBytes > 0 && i < n)
                            {
                                if (rtf[i] == '\r' || rtf[i] == '\n') { i++; continue; }
                                if (rtf[i] == '\\' && i + 3 < n && rtf[i + 1] == '\'')
                                {
                                    i += 4;
                                    skipBytes--;
                                }
                                else if (rtf[i] == '{' || rtf[i] == '}')
                                {
                                    break;
                                }
                                else
                                {
                                    i++;
                                    skipBytes--;
                                }
                            }
                            if (!cur.Skip)
                            {
                                atoms.Add(new RtfCharAtom { Ch = uch, StartOffset = tokStart, EndOffset = i, InShapeText = cur.InShapeText });
                            }
                            continue;
                        }

                        if (!cur.Skip && BreakWords.Contains(word))
                        {
                            char br = word == "tab" ? '\t' : '\n';
                            atoms.Add(new RtfCharAtom { Ch = br, StartOffset = -1, EndOffset = -1, InShapeText = cur.InShapeText });
                        }
                        continue;
                    }

                    // Other control symbol (e.g. \newline)
                    i++;
                    ignorableNext = false;
                    continue;
                }

                // Plain ASCII character
                if (!cur.Skip)
                {
                    atoms.Add(new RtfCharAtom { Ch = c, StartOffset = i, EndOffset = i + 1, InShapeText = cur.InShapeText });
                }
                i++;
            }

            return atoms;
        }

        private static bool TryParseHexByte(string s, int offset, out byte b)
        {
            b = 0;
            if (offset + 2 > s.Length) return false;
            return byte.TryParse(s.Substring(offset, 2), NumberStyles.HexNumber, CultureInfo.InvariantCulture, out b);
        }

        public static string EncodeToRtfText(string text)
        {
            StringBuilder sb = new StringBuilder();
            bool hasNonAscii = false;
            for (int i = 0; i < text.Length; i++)
            {
                if (text[i] > 127) { hasNonAscii = true; break; }
            }

            if (hasNonAscii) sb.Append("{\\uc1");
            for (int i = 0; i < text.Length; i++)
            {
                char ch = text[i];
                if (ch == '\\' || ch == '{' || ch == '}')
                {
                    sb.Append('\\').Append(ch);
                }
                else if (ch == '\r')
                {
                    // skip
                }
                else if (ch == '\n')
                {
                    sb.Append("\\line ");
                }
                else if (ch >= 32 && ch <= 126)
                {
                    sb.Append(ch);
                }
                else
                {
                    short signedCode = (short)(ushort)ch;
                    sb.Append("\\u").Append(signedCode.ToString(CultureInfo.InvariantCulture)).Append('?');
                }
            }
            if (hasNonAscii) sb.Append('}');
            return sb.ToString();
        }

        public static byte[] ReplaceTextInRtf(byte[] rtfRawBytes, string findText, string replaceText, out int replaceCount, out int shapeReplaceCount)
        {
            replaceCount = 0;
            shapeReplaceCount = 0;
            if (string.IsNullOrEmpty(findText)) return rtfRawBytes;

            byte[] clean = TrimTrailingNulls(rtfRawBytes);
            string rtf = Encoding.ASCII.GetString(clean);
            RtfAnalysisResult analysis = Analyze(clean);
            List<RtfCharAtom> atoms = analysis.Atoms;

            // Build flat string from atoms (atoms with StartOffset == -1 act as boundary markers '\0')
            char[] flat = new char[atoms.Count];
            for (int k = 0; k < atoms.Count; k++)
            {
                flat[k] = atoms[k].StartOffset < 0 ? '\0' : atoms[k].Ch;
            }
            string fullStr = new string(flat);

            List<int> matchIndices = new List<int>();
            int searchPos = 0;
            while (searchPos <= fullStr.Length - findText.Length)
            {
                int found = fullStr.IndexOf(findText, searchPos, StringComparison.Ordinal);
                if (found < 0) break;
                matchIndices.Add(found);
                searchPos = found + findText.Length;
            }

            if (matchIndices.Count == 0) return rtfRawBytes;

            string rtfReplacement = EncodeToRtfText(replaceText);

            // Collect atomic byte-range edits (non-overlapping, never deletes braces or control words between atoms!)
            List<KeyValuePair<int, KeyValuePair<int, string>>> edits = new List<KeyValuePair<int, KeyValuePair<int, string>>>();
            foreach (int mStart in matchIndices)
            {
                replaceCount++;
                if (atoms[mStart].InShapeText) shapeReplaceCount++;

                // First atom gets the replacement string
                RtfCharAtom first = atoms[mStart];
                edits.Add(new KeyValuePair<int, KeyValuePair<int, string>>(first.StartOffset, new KeyValuePair<int, string>(first.EndOffset, rtfReplacement)));

                // Subsequent atoms in the match get deleted (keeping any intervening RTF tags/braces balanced!)
                for (int offset = 1; offset < findText.Length; offset++)
                {
                    RtfCharAtom a = atoms[mStart + offset];
                    if (a.StartOffset >= 0)
                    {
                        edits.Add(new KeyValuePair<int, KeyValuePair<int, string>>(a.StartOffset, new KeyValuePair<int, string>(a.EndOffset, "")));
                    }
                }
            }

            // Sort descending by StartOffset and apply cleanly
            edits.Sort(delegate(KeyValuePair<int, KeyValuePair<int, string>> a, KeyValuePair<int, KeyValuePair<int, string>> b)
            {
                return b.Key.CompareTo(a.Key);
            });

            StringBuilder outSb = new StringBuilder(rtf);
            foreach (KeyValuePair<int, KeyValuePair<int, string>> ed in edits)
            {
                int s = ed.Key;
                int e = ed.Value.Key;
                string rep = ed.Value.Value;
                outSb.Remove(s, e - s);
                if (rep.Length > 0) outSb.Insert(s, rep);
            }

            byte[] outBytes = Encoding.ASCII.GetBytes(outSb.ToString());
            return EnsureNullTerminated(outBytes);
        }
    }

    public class MainForm : Form
    {
        private TextBox _txtFind;
        private TextBox _txtReplace;
        private TextBox _txtPreview;
        private TextBox _txtLog;
        private Label _lblStatus;

        private List<ClipFormatBlob> _capturedFormats;
        private byte[] _capturedRtf;
        private byte[] _capturedHtml;
        private byte[] _capturedUnicodeText;
        private uint _cfRtf;
        private uint _cfHtml;

        public MainForm()
        {
            _cfRtf = NativeClipboard.RegisterClipboardFormat("Rich Text Format");
            _cfHtml = NativeClipboard.RegisterClipboardFormat("HTML Format");

            Text = "T-Manual 剪贴板 RTF 格式保真 & 改字验证工具 (v0.2)";
            Size = new Size(840, 740);
            StartPosition = FormStartPosition.CenterScreen;
            Font = new Font("Microsoft YaHei UI", 9F);

            BuildUi();
            LogEnvInfo();
        }

        private void BuildUi()
        {
            Panel topPanel = new Panel();
            topPanel.Dock = DockStyle.Top;
            topPanel.Height = 162;
            topPanel.Padding = new Padding(10);

            Label lblGuide = new Label();
            lblGuide.Text =
                "1 分钟验证步骤：\r\n" +
                "  ① 在 WPS 里选中一段含【浮动表格 + 组合标注图片】的老说明书内容，按 Ctrl+C；\r\n" +
                "  ② 点下方 [1. 读取剪贴板] -> 再点 [2. 仅写回纯 RTF] -> 回 WPS 空白处按 Ctrl+V 看表格和组合图是否完好；\r\n" +
                "  ③ 输入片段里的某个词，点 [3. RTF 底层替换文字并写回剪贴板] -> 回 WPS 按 Ctrl+V 看字变了、格式有没有丢！";
            lblGuide.Location = new Point(10, 6);
            lblGuide.Size = new Size(800, 66);

            Button btnCapture = CreateBtn("1. 读取剪贴板 (抓取母体)", 10, 76, 185, 34);
            btnCapture.BackColor = Color.FromArgb(220, 238, 255);
            btnCapture.Click += delegate { DoCapture(); };

            Button btnWritePureRtf = CreateBtn("2. 清空 -> 仅写回纯 RTF", 205, 76, 175, 34);
            btnWritePureRtf.BackColor = Color.FromArgb(224, 246, 224);
            btnWritePureRtf.Click += delegate { DoWritePureRtf(); };

            Button btnWriteHtml = CreateBtn("对照 A: 仅写回 HTML", 390, 76, 155, 34);
            btnWriteHtml.Click += delegate { DoWritePureHtml(); };

            Button btnWriteAll = CreateBtn("对照 B: 还原全格式快照", 555, 76, 175, 34);
            btnWriteAll.Click += delegate { DoWriteAllFormats(); };

            Label lblFind = new Label();
            lblFind.Text = "要替换的原文字:";
            lblFind.AutoSize = true;
            lblFind.Location = new Point(10, 124);

            _txtFind = new TextBox();
            _txtFind.Location = new Point(112, 121);
            _txtFind.Size = new Size(165, 24);
            _txtFind.Text = "";

            Label lblRep = new Label();
            lblRep.Text = "替换为新值:";
            lblRep.AutoSize = true;
            lblRep.Location = new Point(288, 124);

            _txtReplace = new TextBox();
            _txtReplace.Location = new Point(365, 121);
            _txtReplace.Size = new Size(165, 24);
            _txtReplace.Text = "TEST-NEW-999";

            Button btnRtfReplace = CreateBtn("3. RTF 底层替换并写回剪贴板", 542, 117, 220, 32);
            btnRtfReplace.BackColor = Color.FromArgb(255, 240, 215);
            btnRtfReplace.Click += delegate { DoRtfReplaceAndCopy(); };

            topPanel.Controls.Add(lblGuide);
            topPanel.Controls.Add(btnCapture);
            topPanel.Controls.Add(btnWritePureRtf);
            topPanel.Controls.Add(btnWriteHtml);
            topPanel.Controls.Add(btnWriteAll);
            topPanel.Controls.Add(lblFind);
            topPanel.Controls.Add(_txtFind);
            topPanel.Controls.Add(lblRep);
            topPanel.Controls.Add(_txtReplace);
            topPanel.Controls.Add(btnRtfReplace);

            _lblStatus = new Label();
            _lblStatus.Dock = DockStyle.Top;
            _lblStatus.Height = 24;
            _lblStatus.Padding = new Padding(10, 4, 10, 0);
            _lblStatus.ForeColor = Color.DarkBlue;
            _lblStatus.Text = "状态：等待从 WPS 按 Ctrl+C 复制内容后点击按钮 1...";

            SplitContainer split = new SplitContainer();
            split.Dock = DockStyle.Fill;
            split.Orientation = Orientation.Horizontal;
            split.SplitterDistance = 225;

            // Top pane: decoded RTF text preview
            Panel p1Top = new Panel();
            p1Top.Dock = DockStyle.Top;
            p1Top.Height = 26;
            Label lblPrev = new Label();
            lblPrev.Text = "从原生 RTF 解析出的文字预览（含正文/表格 及 组合图标注文本框内容，可直接复制里面的词填到上面测试替换）：";
            lblPrev.AutoSize = true;
            lblPrev.Location = new Point(10, 5);
            p1Top.Controls.Add(lblPrev);

            _txtPreview = new TextBox();
            _txtPreview.Dock = DockStyle.Fill;
            _txtPreview.Multiline = true;
            _txtPreview.ReadOnly = true;
            _txtPreview.ScrollBars = ScrollBars.Both;
            _txtPreview.Font = new Font("Microsoft YaHei UI", 9F);

            split.Panel1.Controls.Add(_txtPreview);
            split.Panel1.Controls.Add(p1Top);

            // Bottom pane: diagnostic log
            Panel p2Top = new Panel();
            p2Top.Dock = DockStyle.Top;
            p2Top.Height = 30;
            Label lblLog = new Label();
            lblLog.Text = "剪贴板体检与测试日志：";
            lblLog.AutoSize = true;
            lblLog.Location = new Point(10, 7);

            Button btnCopyLog = CreateBtn("复制诊断日志", 530, 2, 110, 25);
            btnCopyLog.Click += delegate
            {
                if (!string.IsNullOrEmpty(_txtLog.Text))
                {
                    Clipboard.SetText(_txtLog.Text);
                    MessageBox.Show("诊断日志已复制！注意：剪贴板已被日志覆盖，若要继续粘贴片段请重新点按钮 2 或 3。", "提示");
                }
            };

            Button btnSaveRtf = CreateBtn("保存样本(.rtf)", 646, 2, 105, 25);
            btnSaveRtf.Click += delegate { SaveCapturedRtfSample(); };

            Button btnClear = CreateBtn("清空", 756, 2, 55, 25);
            btnClear.Click += delegate { _txtLog.Clear(); };

            p2Top.Controls.Add(lblLog);
            p2Top.Controls.Add(btnCopyLog);
            p2Top.Controls.Add(btnSaveRtf);
            p2Top.Controls.Add(btnClear);

            _txtLog = new TextBox();
            _txtLog.Dock = DockStyle.Fill;
            _txtLog.Multiline = true;
            _txtLog.ReadOnly = true;
            _txtLog.ScrollBars = ScrollBars.Both;
            _txtLog.WordWrap = false;
            _txtLog.Font = new Font("Consolas", 9F);
            _txtLog.BackColor = Color.FromArgb(248, 249, 250);

            split.Panel2.Controls.Add(_txtLog);
            split.Panel2.Controls.Add(p2Top);

            Controls.Add(split);
            Controls.Add(_lblStatus);
            Controls.Add(topPanel);
        }

        private static Button CreateBtn(string text, int x, int y, int w, int h)
        {
            Button b = new Button();
            b.Text = text;
            b.Location = new Point(x, y);
            b.Size = new Size(w, h);
            return b;
        }

        private void Log(string msg)
        {
            _txtLog.AppendText(string.Format("[{0}] {1}\r\n", DateTime.Now.ToString("HH:mm:ss"), msg));
        }

        private void LogEnvInfo()
        {
            Log("==================================================");
            Log("T-Manual 剪贴板 RTF 格式保真与改字验证工具 (v0.2)");
            Log("OS: " + Environment.OSVersion.VersionString);
            string wv2 = DetectWebView2Version();
            Log("WebView2 Runtime: " + (string.IsNullOrEmpty(wv2) ? "未安装" : "已安装 v" + wv2));
            Log("==================================================");
        }

        private static string DetectWebView2Version()
        {
            string[] keys = new string[]
            {
                @"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
                @"SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
            };
            foreach (string k in keys)
            {
                using (RegistryKey rk = Registry.LocalMachine.OpenSubKey(k))
                {
                    if (rk != null)
                    {
                        object pv = rk.GetValue("pv");
                        if (pv != null && !string.IsNullOrEmpty(pv.ToString())) return pv.ToString();
                    }
                }
                using (RegistryKey rk = Registry.CurrentUser.OpenSubKey(k))
                {
                    if (rk != null)
                    {
                        object pv = rk.GetValue("pv");
                        if (pv != null && !string.IsNullOrEmpty(pv.ToString())) return pv.ToString();
                    }
                }
            }
            return null;
        }

        private void DoCapture()
        {
            Log("---------- [1] 抓取当前剪贴板全部格式 ----------");
            try
            {
                _capturedFormats = NativeClipboard.CaptureAll(Handle);
                _capturedRtf = null;
                _capturedHtml = null;
                _capturedUnicodeText = null;

                Log("共检测到 " + _capturedFormats.Count + " 种剪贴板格式：");
                foreach (ClipFormatBlob b in _capturedFormats)
                {
                    int len = b.RawBytes == null ? 0 : b.RawBytes.Length;
                    Log(string.Format("  - [{0}] {1} : {2}",
                        b.FormatId,
                        b.FormatName,
                        b.IsMemoryBacked ? (len.ToString("N0") + " bytes") : "(GDI句柄/非内存块)"));

                    if (string.Equals(b.FormatName, "Rich Text Format", StringComparison.OrdinalIgnoreCase) && b.RawBytes != null)
                        _capturedRtf = b.RawBytes;
                    else if (string.Equals(b.FormatName, "HTML Format", StringComparison.OrdinalIgnoreCase) && b.RawBytes != null)
                        _capturedHtml = b.RawBytes;
                    else if (b.FormatId == NativeClipboard.CF_UNICODETEXT && b.RawBytes != null)
                        _capturedUnicodeText = b.RawBytes;
                }

                if (_capturedRtf == null)
                {
                    Log("[WARN] 剪贴板中没有检测到 Rich Text Format (RTF)！请确认是从 WPS 文字正文里按 Ctrl+C 复制的。");
                    _lblStatus.Text = "状态：未检测到 RTF 格式（可查看下方日志列出的格式）。";
                    return;
                }

                RtfAnalysisResult info = RtfEngine.Analyze(_capturedRtf);
                Log(string.Format("[RTF 结构体检] 字节数={0:N0}, CodePage={1}, 含表格={2}, 含浮动表格定位={3}, 含组合图(\\shpgrp)={4}, 含图形(\\shp)={5}, 含图形内文字(\\shptxt)={6}, 含图片={7}",
                    info.RawLength, info.AnsiCodePage, info.HasTables, info.HasFloatingTables,
                    info.HasGroupShapes, info.HasShapes, info.HasShapeText, info.HasPictures));

                StringBuilder previewSb = new StringBuilder();
                previewSb.AppendLine("=== 正文与表格解析文本 ===");
                previewSb.AppendLine(string.IsNullOrEmpty(info.DecodedBodyText) ? "(空)" : info.DecodedBodyText);
                previewSb.AppendLine();
                previewSb.AppendLine("=== 图形 / 组合图标注文本框 (\\shptxt) 解析文本 ===");
                previewSb.AppendLine(string.IsNullOrEmpty(info.DecodedShapeText) ? "(未检测到 \\shptxt)" : info.DecodedShapeText);
                _txtPreview.Text = previewSb.ToString();

                _lblStatus.Text = string.Format("状态：已抓取母体！RTF={0:N0}B, HTML={1:N0}B —— 现在点按钮 2，回 WPS 按 Ctrl+V 验证原样保真！",
                    _capturedRtf.Length, _capturedHtml == null ? 0 : _capturedHtml.Length);
                _lblStatus.ForeColor = Color.DarkGreen;
            }
            catch (Exception ex)
            {
                Log("[ERROR] 抓取剪贴板失败: " + ex.Message);
            }
        }

        private void DoWritePureRtf()
        {
            if (_capturedRtf == null) { Log("[提示] 请先点按钮 1 抓取剪贴板。"); return; }
            try
            {
                List<KeyValuePair<uint, byte[]>> list = new List<KeyValuePair<uint, byte[]>>();
                list.Add(new KeyValuePair<uint, byte[]>(_cfRtf, RtfEngine.EnsureNullTerminated(_capturedRtf)));
                NativeClipboard.WriteFormats(Handle, list);
                Log("[OK] 已清空剪贴板并【仅写入纯 RTF】(" + _capturedRtf.Length + " bytes)。请立刻切到 WPS 按 Ctrl+V 观察表格和组合图是否完好！");
                _lblStatus.Text = "状态：剪贴板现在只有【纯 RTF】—— 请切回 WPS 按 Ctrl+V 验收！";
            }
            catch (Exception ex)
            {
                Log("[ERROR] 写入纯 RTF 失败: " + ex.Message);
            }
        }

        private void DoWritePureHtml()
        {
            if (_capturedHtml == null) { Log("[提示] 抓取的数据中不含 HTML Format。"); return; }
            try
            {
                List<KeyValuePair<uint, byte[]>> list = new List<KeyValuePair<uint, byte[]>>();
                list.Add(new KeyValuePair<uint, byte[]>(_cfHtml, RtfEngine.EnsureNullTerminated(_capturedHtml)));
                NativeClipboard.WriteFormats(Handle, list);
                Log("[OK] 已清空剪贴板并【仅写入 HTML Format】(" + _capturedHtml.Length + " bytes)。可切回 WPS 按 Ctrl+V 对比效果。");
                _lblStatus.Text = "状态：剪贴板现在只有【纯 HTML】—— 可切回 WPS 按 Ctrl+V 对比！";
            }
            catch (Exception ex)
            {
                Log("[ERROR] 写入 HTML 失败: " + ex.Message);
            }
        }

        private void DoWriteAllFormats()
        {
            if (_capturedFormats == null || _capturedFormats.Count == 0) { Log("[提示] 请先点按钮 1 抓取。"); return; }
            try
            {
                List<KeyValuePair<uint, byte[]>> list = new List<KeyValuePair<uint, byte[]>>();
                foreach (ClipFormatBlob b in _capturedFormats)
                {
                    if (b.IsMemoryBacked && b.RawBytes != null && b.RawBytes.Length > 0)
                    {
                        list.Add(new KeyValuePair<uint, byte[]>(b.FormatId, b.RawBytes));
                    }
                }
                NativeClipboard.WriteFormats(Handle, list);
                Log("[OK] 已还原全部 " + list.Count + " 种内存格式到剪贴板。请切回 WPS 按 Ctrl+V 对比！");
                _lblStatus.Text = "状态：已还原【全部剪贴板格式快照】—— 可切回 WPS 按 Ctrl+V 对比！";
            }
            catch (Exception ex)
            {
                Log("[ERROR] 还原全格式失败: " + ex.Message);
            }
        }

        private void DoRtfReplaceAndCopy()
        {
            if (_capturedRtf == null) { Log("[提示] 请先点按钮 1 抓取剪贴板。"); return; }
            string findText = _txtFind.Text;
            string replaceText = _txtReplace.Text;
            if (string.IsNullOrEmpty(findText))
            {
                Log("[提示] 请先在「要替换的原文字」里输入上面预览中出现的某个词。");
                return;
            }
            try
            {
                int totalRep, shapeRep;
                byte[] modifiedRtf = RtfEngine.ReplaceTextInRtf(_capturedRtf, findText, replaceText, out totalRep, out shapeRep);
                if (totalRep == 0)
                {
                    Log(string.Format("[提示] 在 RTF 中未匹配到 \"{0}\"，请核对上方解析文本里的准确文字。", findText));
                    return;
                }

                List<KeyValuePair<uint, byte[]>> list = new List<KeyValuePair<uint, byte[]>>();
                list.Add(new KeyValuePair<uint, byte[]>(_cfRtf, modifiedRtf));
                NativeClipboard.WriteFormats(Handle, list);

                Log(string.Format("[OK] RTF 底层精准替换成功！\"{0}\" -> \"{1}\"，共替换 {2} 处（其中组合图/图形标注内 {3} 处），新 RTF 大小 {4:N0} bytes。",
                    findText, replaceText, totalRep, shapeRep, modifiedRtf.Length));
                Log("请立刻切回 WPS 按 Ctrl+V 验收：文字是否已替换，且表格、字体和组合图片标注完好！");
                _lblStatus.Text = string.Format("状态：已在 RTF 中替换 {0} 处并写入剪贴板 —— 请切回 WPS 按 Ctrl+V 验收！", totalRep);
            }
            catch (Exception ex)
            {
                Log("[ERROR] RTF 替换失败: " + ex.ToString());
            }
        }

        private void SaveCapturedRtfSample()
        {
            if (_capturedRtf == null) { Log("[提示] 尚未抓取 RTF。"); return; }
            try
            {
                string path = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "captured_sample.rtf");
                File.WriteAllBytes(path, RtfEngine.TrimTrailingNulls(_capturedRtf));
                Log("[OK] 已保存原始 RTF 样本: " + path + "（可直接用 WPS 双击打开看格式是否完美）");
            }
            catch (Exception ex)
            {
                Log("[ERROR] 保存失败: " + ex.Message);
            }
        }

        // ==================== Built-in CLI Self-Test Mode ====================

        public static int RunSelfTest()
        {
            // Simulated WPS RTF with GBK Chinese, Unicode escapes, split runs, table, and grouped shape callout!
            string sampleRtf =
                @"{\rtf1\ansi\ansicpg936\deff0" +
                @"{\fonttbl{\f0 SimSun;}}" +
                @"\uc2\pard\trowd\tpvpara\cellx2000\intbl \loch\af0 AC-{\b 3000}\dbch\f0 \'bb\'fa\'d0\'cd \u21151\'b9\'a6\u29575\'c2\'ca 220V\cell\row" +
                @"{\shpgrp{\*\shpinst{\shp{\*\shpinst{\shptxt \pard \u26631\'b1\'ea\u27880\'d7\'a2 1\par}}}}}" +
                @"}";

            byte[] raw = Encoding.ASCII.GetBytes(sampleRtf);
            RtfAnalysisResult info = RtfEngine.Analyze(raw);

            bool ok = info.HasTables && info.HasFloatingTables && info.HasGroupShapes && info.HasShapeText;
            Console.WriteLine("Analyze OK=" + ok + " Body=[" + info.DecodedBodyText.Trim() + "] Shape=[" + info.DecodedShapeText.Trim() + "]");

            int c1, s1;
            byte[] rep1 = RtfEngine.ReplaceTextInRtf(raw, "AC-3000机型", "AC-5000新型", out c1, out s1);
            RtfAnalysisResult after1 = RtfEngine.Analyze(rep1);
            Console.WriteLine("Replace1 count=" + c1 + " shapeCount=" + s1 + " Body=[" + after1.DecodedBodyText.Trim() + "]");

            int c2, s2;
            byte[] rep2 = RtfEngine.ReplaceTextInRtf(rep1, "标注 1", "标注 88", out c2, out s2);
            RtfAnalysisResult after2 = RtfEngine.Analyze(rep2);
            Console.WriteLine("Replace2 count=" + c2 + " shapeCount=" + s2 + " Shape=[" + after2.DecodedShapeText.Trim() + "]");

            // Verify balanced braces
            string finalRtf = Encoding.ASCII.GetString(RtfEngine.TrimTrailingNulls(rep2));
            int depth = 0;
            bool minNegative = false;
            for (int i = 0; i < finalRtf.Length; i++)
            {
                if (finalRtf[i] == '\\' && i + 1 < finalRtf.Length) { i++; continue; }
                if (finalRtf[i] == '{') depth++;
                else if (finalRtf[i] == '}') { depth--; if (depth < 0) minNegative = true; }
            }
            bool bracesBalanced = (depth == 0 && !minNegative);
            bool passed = ok && c1 == 1 && c2 == 1 && s2 == 1 && bracesBalanced &&
                          after2.DecodedBodyText.Contains("AC-5000新型") &&
                          after2.DecodedShapeText.Contains("标注 88");
            Console.WriteLine("BracesBalanced=" + bracesBalanced + " ALL_PASSED=" + passed);
            return passed ? 0 : 1;
        }

        [STAThread]
        public static int Main(string[] args)
        {
            if (args != null && args.Length > 0 && args[0] == "--selftest")
            {
                return RunSelfTest();
            }
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.Run(new MainForm());
            return 0;
        }
    }
}
