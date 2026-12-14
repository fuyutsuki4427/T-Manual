using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;
using System.Xml;
using Microsoft.Win32;

namespace TManualPoc
{
    internal class ShapeEntry
    {
        public string PathLabel;
        public string ShapeName;
        public int ShapeType;
        public bool InsideGroup;
        public int TopShapeIndex;
        public int[] GroupPath; // 1-based child indices inside GroupItems/CanvasItems
        public string Text;

        public override string ToString()
        {
            string shortText = Text == null ? "" : Text.Replace("\r", " ").Replace("\n", " ").Trim();
            if (shortText.Length > 40) shortText = shortText.Substring(0, 40) + "...";
            return string.Format("{0} | [{1}] | \"{2}\"", PathLabel, ShapeName, shortText);
        }
    }

    internal class SimpleStaticHttpServer : IDisposable
    {
        private readonly string _rootDir;
        private readonly int _port;
        private TcpListener _listener;
        private Thread _thread;
        private volatile bool _running;
        private readonly Action<string> _log;

        public bool IsRunning { get { return _running; } }
        public int Port { get { return _port; } }

        public SimpleStaticHttpServer(string rootDir, int port, Action<string> log)
        {
            _rootDir = Path.GetFullPath(rootDir);
            _port = port;
            _log = log;
        }

        public void Start()
        {
            if (_running) return;
            _listener = new TcpListener(IPAddress.Loopback, _port);
            _listener.Start();
            _running = true;
            _thread = new Thread(ListenLoop);
            _thread.IsBackground = true;
            _thread.Start();
            _log(string.Format("[HTTP] 本地静态服务已启动: http://127.0.0.1:{0}/ (目录: {1})", _port, _rootDir));
        }

        public void Stop()
        {
            _running = false;
            try
            {
                if (_listener != null) _listener.Stop();
            }
            catch { }
            _listener = null;
            _log("[HTTP] 本地静态服务已停止。");
        }

        private void ListenLoop()
        {
            while (_running)
            {
                TcpClient client = null;
                try
                {
                    client = _listener.AcceptTcpClient();
                    ThreadPool.QueueUserWorkItem(HandleClient, client);
                }
                catch
                {
                    if (!_running) break;
                    if (client != null)
                    {
                        try { client.Close(); } catch { }
                    }
                }
            }
        }

        private void HandleClient(object state)
        {
            TcpClient client = (TcpClient)state;
            try
            {
                using (client)
                using (NetworkStream ns = client.GetStream())
                {
                    client.ReceiveTimeout = 5000;
                    client.SendTimeout = 5000;

                    byte[] buf = new byte[8192];
                    int read = ns.Read(buf, 0, buf.Length);
                    if (read <= 0) return;

                    string req = Encoding.ASCII.GetString(buf, 0, read);
                    int lineEnd = req.IndexOf("\r\n");
                    if (lineEnd < 0) return;
                    string firstLine = req.Substring(0, lineEnd);
                    string[] parts = firstLine.Split(' ');
                    if (parts.Length < 2) return;

                    string method = parts[0];
                    string rawPath = parts[1];
                    int qIdx = rawPath.IndexOf('?');
                    if (qIdx >= 0) rawPath = rawPath.Substring(0, qIdx);
                    rawPath = Uri.UnescapeDataString(rawPath);

                    if (string.IsNullOrEmpty(rawPath) || rawPath == "/")
                    {
                        rawPath = "/index.html";
                    }

                    string relPath = rawPath.TrimStart('/').Replace('/', Path.DirectorySeparatorChar);
                    string fullPath = Path.GetFullPath(Path.Combine(_rootDir, relPath));

                    if (!fullPath.StartsWith(_rootDir, StringComparison.OrdinalIgnoreCase) || !File.Exists(fullPath))
                    {
                        _log(string.Format("[HTTP] 404 {0} {1}", method, rawPath));
                        byte[] body404 = Encoding.UTF8.GetBytes("Not Found: " + rawPath);
                        WriteResponse(ns, "404 Not Found", "text/plain; charset=utf-8", body404);
                        return;
                    }

                    byte[] data = File.ReadAllBytes(fullPath);
                    string mime = GetMimeType(fullPath);
                    _log(string.Format("[HTTP] 200 {0} {1} ({2} bytes)", method, rawPath, data.Length));
                    WriteResponse(ns, "200 OK", mime, method == "HEAD" ? new byte[0] : data);
                }
            }
            catch (Exception ex)
            {
                if (_running) _log("[HTTP] 请求处理异常: " + ex.Message);
            }
        }

        private static void WriteResponse(NetworkStream ns, string status, string contentType, byte[] body)
        {
            string headers =
                "HTTP/1.1 " + status + "\r\n" +
                "Content-Type: " + contentType + "\r\n" +
                "Content-Length: " + body.Length + "\r\n" +
                "Access-Control-Allow-Origin: *\r\n" +
                "Cache-Control: no-cache, no-store, must-revalidate\r\n" +
                "Connection: close\r\n\r\n";
            byte[] headerBytes = Encoding.ASCII.GetBytes(headers);
            ns.Write(headerBytes, 0, headerBytes.Length);
            if (body.Length > 0) ns.Write(body, 0, body.Length);
            ns.Flush();
        }

        private static string GetMimeType(string path)
        {
            string ext = Path.GetExtension(path).ToLowerInvariant();
            if (ext == ".html" || ext == ".htm") return "text/html; charset=utf-8";
            if (ext == ".js") return "application/javascript; charset=utf-8";
            if (ext == ".xml") return "application/xml; charset=utf-8";
            if (ext == ".css") return "text/css; charset=utf-8";
            if (ext == ".json") return "application/json; charset=utf-8";
            if (ext == ".png") return "image/png";
            if (ext == ".svg") return "image/svg+xml";
            return "application/octet-stream";
        }

        public void Dispose()
        {
            Stop();
        }
    }

    public class MainForm : Form
    {
        private CheckBox _chkTopMost;
        private TabControl _tabs;
        private TextBox _txtLog;

        // Tab A controls
        private ListBox _lstShapes;
        private TextBox _txtFind;
        private TextBox _txtReplace;
        private Label _lblFragmentStatus;

        // Tab B controls
        private Label _lblServerStatus;
        private Label _lblAddonStatus;

        private readonly List<ShapeEntry> _scannedShapes = new List<ShapeEntry>();
        private SimpleStaticHttpServer _httpServer;
        private readonly string _exeDir;
        private readonly string _pocDataDir;
        private readonly string _fragmentPath;
        private readonly string _addonSrcDir;
        private const int AddonPort = 38890;
        private const string AddonName = "TManualPoc";
        private const string AddonVersion = "0.0.1";

        public MainForm()
        {
            _exeDir = AppDomain.CurrentDomain.BaseDirectory;
            _pocDataDir = Path.Combine(_exeDir, "poc_data");
            _fragmentPath = Path.Combine(_pocDataDir, "fragment_latest.docx");
            _addonSrcDir = Path.Combine(_exeDir, "wps-addon");

            Text = "T-Manual 可行性验证工具 (POC v0.1)";
            Size = new Size(820, 740);
            StartPosition = FormStartPosition.CenterScreen;
            Font = new Font("Microsoft YaHei UI", 9F);

            BuildUi();
            FormClosing += delegate { if (_httpServer != null) _httpServer.Stop(); };

            Log("==================================================");
            Log("T-Manual 双路线可行性验证工具已启动");
            Log("程序目录: " + _exeDir);
            Log("建议先打开一份测试用的 WPS 说明书（最好含复杂表格和组合标注图），再依次点击按钮测试。");
            Log("==================================================");
            RefreshAddonStatus();
        }

        private void BuildUi()
        {
            Panel topBar = new Panel();
            topBar.Dock = DockStyle.Top;
            topBar.Height = 36;
            topBar.Padding = new Padding(10, 6, 10, 4);

            Label lblTitle = new Label();
            lblTitle.Text = "目标环境：Win10 21H2 + WPS 商业版 (COM 伴侣 & 原生 JSAPI 加载项双验证)";
            lblTitle.AutoSize = true;
            lblTitle.Font = new Font("Microsoft YaHei UI", 9.5F, FontStyle.Bold);
            lblTitle.Location = new Point(10, 8);

            _chkTopMost = new CheckBox();
            _chkTopMost.Text = "窗口置顶 (体验伴侣模式)";
            _chkTopMost.AutoSize = true;
            _chkTopMost.Anchor = AnchorStyles.Top | AnchorStyles.Right;
            _chkTopMost.Location = new Point(620, 8);
            _chkTopMost.CheckedChanged += delegate { TopMost = _chkTopMost.Checked; };

            topBar.Controls.Add(lblTitle);
            topBar.Controls.Add(_chkTopMost);

            _tabs = new TabControl();
            _tabs.Dock = DockStyle.Top;
            _tabs.Height = 415;

            TabPage tabA = new TabPage("方案 A：独立伴侣 (WPS COM + 剪贴板)");
            BuildTabA(tabA);

            TabPage tabB = new TabPage("方案 B：WPS 原生侧边栏加载项 (JSAPI)");
            BuildTabB(tabB);

            _tabs.TabPages.Add(tabA);
            _tabs.TabPages.Add(tabB);

            Panel logToolbar = new Panel();
            logToolbar.Dock = DockStyle.Top;
            logToolbar.Height = 34;
            logToolbar.Padding = new Padding(8, 4, 8, 4);

            Label lblLogTitle = new Label();
            lblLogTitle.Text = "诊断日志 (可直接复制或保存发给我分析)：";
            lblLogTitle.AutoSize = true;
            lblLogTitle.Location = new Point(10, 9);

            Button btnCopyLog = CreateBtn("复制全部日志", 470, 4, 105, 26);
            btnCopyLog.Click += delegate
            {
                if (!string.IsNullOrEmpty(_txtLog.Text))
                {
                    Clipboard.SetText(_txtLog.Text);
                    MessageBox.Show("已复制到剪贴板，直接粘贴发回即可。", "提示");
                }
            };

            Button btnSaveLog = CreateBtn("保存报告(.txt)", 582, 4, 110, 26);
            btnSaveLog.Click += delegate { SaveReportToFile(); };

            Button btnClearLog = CreateBtn("清空", 698, 4, 70, 26);
            btnClearLog.Click += delegate { _txtLog.Clear(); };

            logToolbar.Controls.Add(lblLogTitle);
            logToolbar.Controls.Add(btnCopyLog);
            logToolbar.Controls.Add(btnSaveLog);
            logToolbar.Controls.Add(btnClearLog);

            _txtLog = new TextBox();
            _txtLog.Dock = DockStyle.Fill;
            _txtLog.Multiline = true;
            _txtLog.ReadOnly = true;
            _txtLog.ScrollBars = ScrollBars.Both;
            _txtLog.WordWrap = false;
            _txtLog.Font = new Font("Consolas", 9F);
            _txtLog.BackColor = Color.FromArgb(248, 249, 250);

            Controls.Add(_txtLog);
            Controls.Add(logToolbar);
            Controls.Add(_tabs);
            Controls.Add(topBar);
        }

        private void BuildTabA(TabPage tab)
        {
            tab.Padding = new Padding(10);

            // Step 1 & 2 buttons
            Button btnCheck = CreateBtn("1. 环境体检 & 连接 WPS", 10, 10, 180, 32);
            btnCheck.BackColor = Color.FromArgb(225, 240, 255);
            btnCheck.Click += delegate { RunEnvAndComCheck(); };

            Button btnScanShapes = CreateBtn("2. 扫描组合图片与数字标注", 200, 10, 195, 32);
            btnScanShapes.Click += delegate { ScanDocumentShapes(); };

            Button btnExtract = CreateBtn("3. 提取 WPS 选区为片段", 405, 10, 180, 32);
            btnExtract.Click += delegate { ExtractSelectionToFragment(); };

            Button btnInsert = CreateBtn("4. 插入片段到光标处", 595, 10, 175, 32);
            btnInsert.Click += delegate { InsertFragmentAtCursor(); };

            _lblFragmentStatus = new Label();
            _lblFragmentStatus.Text = "当前片段：尚未提取（请在 WPS 中选中含表格和组合图的区域，再点按钮 3）";
            _lblFragmentStatus.AutoSize = true;
            _lblFragmentStatus.ForeColor = Color.DimGray;
            _lblFragmentStatus.Location = new Point(12, 48);

            // Shapes list
            Label lblShapes = new Label();
            lblShapes.Text = "扫描到的浮动图形 / 组合图片内文字标注（选中某一项后可点下方按钮测试定位或改字）：";
            lblShapes.AutoSize = true;
            lblShapes.Location = new Point(12, 74);

            _lstShapes = new ListBox();
            _lstShapes.Location = new Point(12, 96);
            _lstShapes.Size = new Size(758, 175);
            _lstShapes.HorizontalScrollbar = true;
            _lstShapes.Font = new Font("Consolas", 9F);

            // Find & Replace row
            GroupBox grpVar = new GroupBox();
            grpVar.Text = "变量快捷定位 & 改字测试（正文/表格 & 组合图片标注）";
            grpVar.Location = new Point(12, 280);
            grpVar.Size = new Size(758, 98);

            Label lblFind = new Label();
            lblFind.Text = "查找内容:";
            lblFind.AutoSize = true;
            lblFind.Location = new Point(12, 26);

            _txtFind = new TextBox();
            _txtFind.Text = "1";
            _txtFind.Location = new Point(78, 23);
            _txtFind.Size = new Size(150, 24);

            Label lblRep = new Label();
            lblRep.Text = "替换为:";
            lblRep.AutoSize = true;
            lblRep.Location = new Point(242, 26);

            _txtReplace = new TextBox();
            _txtReplace.Text = "99";
            _txtReplace.Location = new Point(295, 23);
            _txtReplace.Size = new Size(150, 24);

            Button btnFindBody = CreateBtn("5. 正文/表格 定位下一个", 12, 56, 175, 30);
            btnFindBody.Click += delegate { FindNextInBody(); };

            Button btnRepBody = CreateBtn("6. 替换当前选中正文", 195, 56, 165, 30);
            btnRepBody.Click += delegate { ReplaceCurrentSelection(); };

            Button btnLocateShape = CreateBtn("7. 定位上方选中组合图标注", 370, 56, 185, 30);
            btnLocateShape.Click += delegate { LocateSelectedShape(); };

            Button btnEditShape = CreateBtn("8. 修改选中组合图标注文字", 563, 56, 183, 30);
            btnEditShape.Click += delegate { EditSelectedShapeText(); };

            grpVar.Controls.Add(lblFind);
            grpVar.Controls.Add(_txtFind);
            grpVar.Controls.Add(lblRep);
            grpVar.Controls.Add(_txtReplace);
            grpVar.Controls.Add(btnFindBody);
            grpVar.Controls.Add(btnRepBody);
            grpVar.Controls.Add(btnLocateShape);
            grpVar.Controls.Add(btnEditShape);

            tab.Controls.Add(btnCheck);
            tab.Controls.Add(btnScanShapes);
            tab.Controls.Add(btnExtract);
            tab.Controls.Add(btnInsert);
            tab.Controls.Add(_lblFragmentStatus);
            tab.Controls.Add(lblShapes);
            tab.Controls.Add(_lstShapes);
            tab.Controls.Add(grpVar);
        }

        private void BuildTabB(TabPage tab)
        {
            tab.Padding = new Padding(12);

            Label lblIntro = new Label();
            lblIntro.Text =
                "方案 B 用于验证公司 WPS 商业版是否允许加载本地原生 JSAPI 侧边栏加载项。\r\n" +
                "测试步骤：\r\n" +
                "  ① 先点「模式 1：启动本地服务并注册 HTTP 加载项」（本程序需保持打开状态提供静态文件）；\r\n" +
                "  ② 彻底退出所有 WPS 进程（包含系统托盘右下角 WPS 图标右键退出），再重新打开 WPS 文字；\r\n" +
                "  ③ 查看顶部菜单栏是否出现「T-Manual 验证」选项卡，点里面的按钮打开右侧边栏测试；\r\n" +
                "  ④ 如果模式 1 被防火墙拦截，再试「模式 2：纯离线目录模式」；测完随时点「一键还原清理」。";
            lblIntro.Location = new Point(14, 12);
            lblIntro.Size = new Size(755, 115);

            _lblServerStatus = new Label();
            _lblServerStatus.Location = new Point(14, 134);
            _lblServerStatus.Size = new Size(755, 22);
            _lblServerStatus.ForeColor = Color.DarkBlue;

            _lblAddonStatus = new Label();
            _lblAddonStatus.Location = new Point(14, 160);
            _lblAddonStatus.Size = new Size(755, 42);
            _lblAddonStatus.ForeColor = Color.DarkGreen;

            Button btnModeHttp = CreateBtn("模式 1：启动本地 HTTP 服务 + 注册加载项 (推荐)", 14, 212, 340, 38);
            btnModeHttp.BackColor = Color.FromArgb(225, 245, 225);
            btnModeHttp.Click += delegate { RegisterHttpAddon(); };

            Button btnModeOffline = CreateBtn("模式 2：纯离线目录注册 (无本地端口)", 368, 212, 260, 38);
            btnModeOffline.Click += delegate { RegisterOfflineFolderAddon(); };

            Button btnCleanup = CreateBtn("一键还原 / 卸载加载项", 14, 264, 220, 36);
            btnCleanup.BackColor = Color.FromArgb(255, 232, 232);
            btnCleanup.Click += delegate { CleanupWpsAddon(); };

            Button btnInspectCfg = CreateBtn("读取当前 publish.xml 和 oem.ini", 248, 264, 240, 36);
            btnInspectCfg.Click += delegate { DumpWpsAddonConfigs(); };

            Button btnStopHttp = CreateBtn("停止本地 HTTP 服务", 502, 264, 165, 36);
            btnStopHttp.Click += delegate
            {
                if (_httpServer != null) _httpServer.Stop();
                RefreshAddonStatus();
            };

            Label lblNote = new Label();
            lblNote.Text = "提示：所有修改仅针对当前用户目录 (%APPDATA%\\kingsoft\\wps\\jsaddons)，不会改动 Program Files，且注册前会自动备份原 publish.xml。";
            lblNote.ForeColor = Color.DimGray;
            lblNote.Location = new Point(14, 316);
            lblNote.Size = new Size(755, 40);

            tab.Controls.Add(lblIntro);
            tab.Controls.Add(_lblServerStatus);
            tab.Controls.Add(_lblAddonStatus);
            tab.Controls.Add(btnModeHttp);
            tab.Controls.Add(btnModeOffline);
            tab.Controls.Add(btnCleanup);
            tab.Controls.Add(btnInspectCfg);
            tab.Controls.Add(btnStopHttp);
            tab.Controls.Add(lblNote);
        }

        private static Button CreateBtn(string text, int x, int y, int w, int h)
        {
            Button btn = new Button();
            btn.Text = text;
            btn.Location = new Point(x, y);
            btn.Size = new Size(w, h);
            return btn;
        }

        private void Log(string msg)
        {
            if (InvokeRequired)
            {
                BeginInvoke(new Action<string>(Log), msg);
                return;
            }
            string line = string.Format("[{0}] {1}\r\n", DateTime.Now.ToString("HH:mm:ss"), msg);
            _txtLog.AppendText(line);
        }

        // ==================== Environment & COM Helpers ====================

        private dynamic ConnectWps(out string usedProgId)
        {
            string[] progIds = new string[] { "Kwps.Application", "KWPS.Application", "Word.Application" };
            foreach (string pid in progIds)
            {
                try
                {
                    object obj = Marshal.GetActiveObject(pid);
                    if (obj != null)
                    {
                        usedProgId = pid;
                        return obj;
                    }
                }
                catch (COMException)
                {
                    // try next
                }
                catch (Exception ex)
                {
                    Log("  尝试 " + pid + " 异常: " + ex.Message);
                }
            }
            usedProgId = null;
            return null;
        }

        private void RunEnvAndComCheck()
        {
            Log("---------- [1] 开始环境体检 & WPS COM 连接测试 ----------");
            try
            {
                Log("OS: " + Environment.OSVersion.VersionString + " (64-bit OS: " + Environment.Is64BitOperatingSystem + ")");
                Log(".NET Runtime: " + Environment.Version.ToString());

                // Check WebView2
                string wv2 = DetectWebView2Version();
                Log("WebView2 Runtime: " + (string.IsNullOrEmpty(wv2) ? "未检测到（正式版若用 WebView2 需附带离线安装包）" : "已安装 v" + wv2));

                // Check WPS processes
                Process[] wpsProcs = Process.GetProcessesByName("wps");
                Log("当前运行中的 wps.exe 进程数: " + wpsProcs.Length);
                string wpsDir = null;
                if (wpsProcs.Length > 0)
                {
                    try
                    {
                        string exePath = wpsProcs[0].MainModule.FileName;
                        Log("wps.exe 路径: " + exePath);
                        wpsDir = Path.GetDirectoryName(exePath);
                    }
                    catch (Exception ex)
                    {
                        Log("读取 wps.exe 路径受限 (可能权限/DLP隔离): " + ex.Message);
                    }
                }

                // Check oem.ini
                string oemPath = FindWpsOemIni(wpsDir);
                if (!string.IsNullOrEmpty(oemPath) && File.Exists(oemPath))
                {
                    Log("找到 oem.ini: " + oemPath);
                    InspectOemIni(oemPath);
                }
                else
                {
                    Log("未自动定位到 oem.ini（不影响 COM 测试）。");
                }

                // Check jsaddons dir
                string jsAddonsDir = GetWpsJsAddonsDir();
                Log("WPS jsaddons 用户目录: " + jsAddonsDir + " (存在: " + Directory.Exists(jsAddonsDir) + ")");

                // Connect COM
                string progId;
                dynamic app = ConnectWps(out progId);
                if (app == null)
                {
                    Log("[FAIL] 未能通过 COM 连接到运行中的 WPS！");
                    Log("可能原因：1) 尚未打开 WPS 文字文档；2) WPS 以管理员权限运行而本工具是普通权限；3) 商业版 COM 或加密策略拦截。");
                    return;
                }

                Log("[OK] 成功通过 COM 连接 WPS！ProgID = " + progId);
                SafeLogComProp("WPS Version", delegate { return app.Version; });
                SafeLogComProp("WPS Build", delegate { return app.Build; });
                SafeLogComProp("已打开文档数", delegate { return app.Documents.Count; });

                if (Convert.ToInt32(app.Documents.Count) == 0)
                {
                    Log("[提示] 当前 WPS 没有打开任何文档，请打开一份测试说明书后再点按钮。");
                    return;
                }

                dynamic doc = app.ActiveDocument;
                SafeLogComProp("当前活动文档", delegate { return doc.Name; });
                SafeLogComProp("文档完整路径", delegate { return doc.FullName; });
                SafeLogComProp("只读状态", delegate { return doc.ReadOnly; });

                int tableCount = Convert.ToInt32(doc.Tables.Count);
                int wrappedTables = 0;
                for (int t = 1; t <= tableCount; t++)
                {
                    try
                    {
                        dynamic tbl = doc.Tables.Item(t);
                        if (Convert.ToInt32(tbl.Rows.WrapAroundText) != 0) wrappedTables++;
                    }
                    catch { }
                }
                Log(string.Format("表格总数: {0} (其中浮动/文字环绕表格: {1})", tableCount, wrappedTables));
                SafeLogComProp("嵌入式图片(InlineShapes)数", delegate { return doc.InlineShapes.Count; });
                SafeLogComProp("浮动图形/组合图/文本框(Shapes)数", delegate { return doc.Shapes.Count; });

                try
                {
                    string selText = Convert.ToString(app.Selection.Text);
                    if (selText != null && selText.Length > 80) selText = selText.Substring(0, 80) + "...";
                    Log("当前选区文本预览: " + (selText == null ? "(null)" : selText.Replace("\r", "\\r").Replace("\a", "\\a")));
                }
                catch (Exception ex)
                {
                    Log("读取 Selection.Text 异常: " + ex.Message);
                }

                Log("[DONE] 环境体检 & COM 连接完成！");
            }
            catch (Exception ex)
            {
                Log("[ERROR] 体检异常: " + ex.ToString());
            }
        }

        private void SafeLogComProp(string label, Func<object> getter)
        {
            try
            {
                object v = getter();
                Log(label + ": " + (v == null ? "(null)" : v.ToString()));
            }
            catch (Exception ex)
            {
                Log(label + ": <读取失败: " + ex.Message + ">");
            }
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

        private static string FindWpsOemIni(string wpsExeDir)
        {
            List<string> candidates = new List<string>();
            if (!string.IsNullOrEmpty(wpsExeDir))
            {
                candidates.Add(Path.Combine(wpsExeDir, "cfgs", "oem.ini"));
                DirectoryInfo parent = Directory.GetParent(wpsExeDir);
                if (parent != null)
                {
                    candidates.Add(Path.Combine(parent.FullName, "office6", "cfgs", "oem.ini"));
                }
            }
            string[] regPaths = new string[]
            {
                @"SOFTWARE\WOW6432Node\Kingsoft\Office\6.0\Common",
                @"SOFTWARE\Kingsoft\Office\6.0\Common"
            };
            foreach (string rp in regPaths)
            {
                try
                {
                    using (RegistryKey rk = Registry.LocalMachine.OpenSubKey(rp))
                    {
                        if (rk != null)
                        {
                            object root = rk.GetValue("InstallRoot");
                            if (root != null)
                            {
                                candidates.Add(Path.Combine(root.ToString(), "office6", "cfgs", "oem.ini"));
                            }
                        }
                    }
                }
                catch { }
            }
            foreach (string c in candidates)
            {
                if (File.Exists(c)) return c;
            }
            return null;
        }

        private void InspectOemIni(string oemPath)
        {
            try
            {
                string[] lines = File.ReadAllLines(oemPath, Encoding.UTF8);
                foreach (string raw in lines)
                {
                    string line = raw.Trim();
                    if (line.StartsWith("JsApi", StringComparison.OrdinalIgnoreCase) ||
                        line.StartsWith("JSPlugins", StringComparison.OrdinalIgnoreCase) ||
                        line.Equals("[support]", StringComparison.OrdinalIgnoreCase) ||
                        line.Equals("[server]", StringComparison.OrdinalIgnoreCase))
                    {
                        Log("  [oem.ini] " + line);
                    }
                }
            }
            catch (Exception ex)
            {
                Log("  读取 oem.ini 失败: " + ex.Message);
            }
        }

        // ==================== Scan Grouped Shapes & Callouts ====================

        private void ScanDocumentShapes()
        {
            Log("---------- [2] 开始扫描文档中的浮动图形与组合图片标注 ----------");
            _scannedShapes.Clear();
            _lstShapes.Items.Clear();

            string progId;
            dynamic app = ConnectWps(out progId);
            if (app == null)
            {
                Log("[FAIL] 未连接到 WPS，请先打开文档。");
                return;
            }

            try
            {
                dynamic doc = app.ActiveDocument;
                int count = Convert.ToInt32(doc.Shapes.Count);
                Log("顶级 Shapes 数量: " + count);

                int groupCount = 0;
                for (int i = 1; i <= count; i++)
                {
                    dynamic shp = doc.Shapes.Item(i);
                    int sType = SafeGetInt(delegate { return shp.Type; }, -999);
                    string sName = SafeGetString(delegate { return shp.Name; }, "Shape#" + i);

                    if (sType == 6) // msoGroup
                    {
                        groupCount++;
                        Log(string.Format("发现组合图形 Shape[{0}] Name={1} (Type=6 msoGroup)", i, sName));
                        ScanGroupChildren(shp, i, new int[0], "组合图#" + i);
                    }
                    else if (sType == 20) // msoCanvas
                    {
                        Log(string.Format("发现绘图画布 Shape[{0}] Name={1} (Type=20 msoCanvas)", i, sName));
                        ScanCanvasChildren(shp, i, new int[0], "画布#" + i);
                    }
                    else
                    {
                        string txt;
                        if (TryReadShapeText(shp, out txt))
                        {
                            AddShapeEntry("浮动图形#" + i, sName, sType, false, i, new int[0], txt);
                        }
                    }
                }

                Log(string.Format("[OK] 扫描结束：发现组合图 {0} 个，含文字的图形/标注共 {1} 项。", groupCount, _scannedShapes.Count));
                if (_scannedShapes.Count == 0)
                {
                    Log("提示：如果文档里有组合图片但这里显示 0，可能图片处于嵌入式画布或页眉页脚，请把日志发给我分析。");
                }
            }
            catch (Exception ex)
            {
                Log("[ERROR] 扫描 Shapes 异常: " + ex.Message);
            }
        }

        private void ScanGroupChildren(dynamic groupShape, int topIndex, int[] parentPath, string labelPrefix)
        {
            int childCount = SafeGetInt(delegate { return groupShape.GroupItems.Count; }, 0);
            Log("  " + labelPrefix + " 内含子元素数量: " + childCount);
            for (int j = 1; j <= childCount; j++)
            {
                try
                {
                    dynamic child = groupShape.GroupItems.Item(j);
                    int cType = SafeGetInt(delegate { return child.Type; }, -999);
                    string cName = SafeGetString(delegate { return child.Name; }, "Item#" + j);
                    int[] curPath = AppendInt(parentPath, j);
                    string curLabel = labelPrefix + "->子项#" + j;

                    if (cType == 6)
                    {
                        ScanGroupChildren(child, topIndex, curPath, curLabel + "(嵌套组合)");
                    }
                    else
                    {
                        string txt;
                        if (TryReadShapeText(child, out txt))
                        {
                            AddShapeEntry(curLabel, cName, cType, true, topIndex, curPath, txt);
                        }
                    }
                }
                catch (Exception ex)
                {
                    Log("  读取子项#" + j + " 异常: " + ex.Message);
                }
            }
        }

        private void ScanCanvasChildren(dynamic canvasShape, int topIndex, int[] parentPath, string labelPrefix)
        {
            int childCount = SafeGetInt(delegate { return canvasShape.CanvasItems.Count; }, 0);
            Log("  " + labelPrefix + " 内含画布子元素数量: " + childCount);
            for (int j = 1; j <= childCount; j++)
            {
                try
                {
                    dynamic child = canvasShape.CanvasItems.Item(j);
                    int cType = SafeGetInt(delegate { return child.Type; }, -999);
                    string cName = SafeGetString(delegate { return child.Name; }, "CanvasItem#" + j);
                    int[] curPath = AppendInt(parentPath, j);
                    string curLabel = labelPrefix + "->子项#" + j;

                    if (cType == 6)
                    {
                        ScanGroupChildren(child, topIndex, curPath, curLabel + "(组合)");
                    }
                    else
                    {
                        string txt;
                        if (TryReadShapeText(child, out txt))
                        {
                            AddShapeEntry(curLabel, cName, cType, true, topIndex, curPath, txt);
                        }
                    }
                }
                catch (Exception ex)
                {
                    Log("  读取画布子项#" + j + " 异常: " + ex.Message);
                }
            }
        }

        private void AddShapeEntry(string pathLabel, string name, int type, bool insideGroup, int topIdx, int[] groupPath, string text)
        {
            ShapeEntry entry = new ShapeEntry
            {
                PathLabel = pathLabel,
                ShapeName = name,
                ShapeType = type,
                InsideGroup = insideGroup,
                TopShapeIndex = topIdx,
                GroupPath = groupPath,
                Text = text
            };
            _scannedShapes.Add(entry);
            _lstShapes.Items.Add(entry);
            Log("  [标注文本] " + entry.ToString());
        }

        private static bool TryReadShapeText(dynamic shp, out string text)
        {
            text = null;
            try
            {
                int hasText = Convert.ToInt32(shp.TextFrame.HasText);
                if (hasText != 0)
                {
                    text = Convert.ToString(shp.TextFrame.TextRange.Text);
                    if (!string.IsNullOrEmpty(text))
                    {
                        text = text.TrimEnd('\r', '\n', '\a');
                        return true;
                    }
                }
            }
            catch { }

            try
            {
                int hasText2 = Convert.ToInt32(shp.TextFrame2.HasText);
                if (hasText2 != 0)
                {
                    text = Convert.ToString(shp.TextFrame2.TextRange.Text);
                    if (!string.IsNullOrEmpty(text))
                    {
                        text = text.TrimEnd('\r', '\n', '\a');
                        return true;
                    }
                }
            }
            catch { }

            return false;
        }

        private dynamic ResolveShapeByEntry(dynamic doc, ShapeEntry entry, out dynamic topShape)
        {
            topShape = doc.Shapes.Item(entry.TopShapeIndex);
            dynamic current = topShape;
            if (entry.GroupPath != null)
            {
                foreach (int idx in entry.GroupPath)
                {
                    int curType = SafeGetInt(delegate { return current.Type; }, -999);
                    if (curType == 20)
                        current = current.CanvasItems.Item(idx);
                    else
                        current = current.GroupItems.Item(idx);
                }
            }
            return current;
        }

        // ==================== Extract & Insert Fragment ====================

        private void ExtractSelectionToFragment()
        {
            Log("---------- [3] 提取当前 WPS 选区为原生 .docx 片段 ----------");
            string progId;
            dynamic app = ConnectWps(out progId);
            if (app == null)
            {
                Log("[FAIL] 未连接到 WPS。");
                return;
            }

            try
            {
                Directory.CreateDirectory(_pocDataDir);
                dynamic srcDoc = app.ActiveDocument;

                int selStart = SafeGetInt(delegate { return app.Selection.Start; }, 0);
                int selEnd = SafeGetInt(delegate { return app.Selection.End; }, 0);
                int shapeSelCount = SafeGetInt(delegate { return app.Selection.ShapeRange.Count; }, 0);
                Log(string.Format("选区范围: Start={0}, End={1}, 选中浮动图形数={2}", selStart, selEnd, shapeSelCount));

                if (selStart == selEnd && shapeSelCount == 0)
                {
                    Log("[提示] 当前 WPS 里似乎没有选中任何内容，请先用鼠标拖选一段含表格和组合图的内容再试。");
                    return;
                }

                // 1) Copy selection & inspect clipboard formats
                app.Selection.Copy();
                Thread.Sleep(250);
                InspectClipboardFormats();

                // 2) Create temp doc in WPS and paste
                dynamic tmpDoc = null;
                try
                {
                    tmpDoc = app.Documents.Add(Type.Missing, Type.Missing, Type.Missing, false);
                }
                catch
                {
                    Log("  Documents.Add(Visible=false) 不支持，回退为普通 Documents.Add()");
                    tmpDoc = app.Documents.Add();
                }

                tmpDoc.Range().Paste();
                Thread.Sleep(200);

                if (File.Exists(_fragmentPath)) File.Delete(_fragmentPath);

                try
                {
                    tmpDoc.SaveAs2(_fragmentPath, 16); // wdFormatDocumentDefault (.docx)
                }
                catch
                {
                    tmpDoc.SaveAs(_fragmentPath, 16);
                }

                tmpDoc.Close(0); // wdDoNotSaveChanges
                try { srcDoc.Activate(); } catch { }

                if (File.Exists(_fragmentPath))
                {
                    FileInfo fi = new FileInfo(_fragmentPath);
                    byte[] head = new byte[Math.Min(8, (int)fi.Length)];
                    using (FileStream fs = File.OpenRead(_fragmentPath))
                    {
                        fs.Read(head, 0, head.Length);
                    }
                    bool isZipHeader = head.Length >= 4 && head[0] == 0x50 && head[1] == 0x4B && head[2] == 0x03 && head[3] == 0x04;
                    Log(string.Format("[OK] 片段已保存: {0} ({1} bytes)", _fragmentPath, fi.Length));
                    Log("文件头检测: " + BitConverter.ToString(head) + (isZipHeader ? " -> 标准明文 .docx (ZIP头)" : " -> 非标准ZIP头（已被公司透明加密保护，属正常现象，WPS插入时会自动解密！）"));
                    _lblFragmentStatus.Text = string.Format("已提取片段：{0} ({1:N0} 字节) —— 现在可在 WPS 另找空白处点按钮 4 测试插入！", Path.GetFileName(_fragmentPath), fi.Length);
                    _lblFragmentStatus.ForeColor = Color.DarkGreen;
                }
                else
                {
                    Log("[FAIL] SaveAs 执行完但未在磁盘找到片段文件。");
                }
            }
            catch (Exception ex)
            {
                Log("[ERROR] 提取片段异常: " + ex.ToString());
            }
        }

        private void InspectClipboardFormats()
        {
            try
            {
                IDataObject dataObj = Clipboard.GetDataObject();
                if (dataObj == null)
                {
                    Log("剪贴板体检: Clipboard.GetDataObject() 返回 null");
                    return;
                }
                string[] formats = dataObj.GetFormats();
                Log("剪贴板体检：共捕获 " + formats.Length + " 种格式: " + string.Join(", ", formats));

                if (dataObj.GetDataPresent("HTML Format"))
                {
                    object html = dataObj.GetData("HTML Format");
                    Log("  - HTML Format 长度: " + (html == null ? 0 : html.ToString().Length));
                }
                if (dataObj.GetDataPresent("Rich Text Format"))
                {
                    object rtf = dataObj.GetData("Rich Text Format");
                    Log("  - Rich Text Format (RTF) 长度: " + (rtf == null ? 0 : rtf.ToString().Length));
                }
            }
            catch (Exception ex)
            {
                Log("剪贴板体检异常: " + ex.Message);
            }
        }

        private void InsertFragmentAtCursor()
        {
            Log("---------- [4] 测试高保真插入片段到 WPS 光标处 ----------");
            if (!File.Exists(_fragmentPath))
            {
                Log("[提示] 尚未提取片段文件，请先点击按钮 3。");
                return;
            }
            string progId;
            dynamic app = ConnectWps(out progId);
            if (app == null)
            {
                Log("[FAIL] 未连接到 WPS。");
                return;
            }
            try
            {
                app.Selection.InsertFile(_fragmentPath);
                try { app.Activate(); } catch { }
                Log("[OK] InsertFile 执行成功！请立刻切回 WPS 检查：1) 浮动表格是否保真；2) 组合图片和数字标注是否仍可单独选中编辑！");
            }
            catch (Exception ex)
            {
                Log("[ERROR] InsertFile 失败: " + ex.Message);
            }
        }

        // ==================== Locate & Edit Variables ====================

        private void FindNextInBody()
        {
            string keyword = _txtFind.Text;
            if (string.IsNullOrEmpty(keyword))
            {
                Log("[提示] 请先输入要查找的内容。");
                return;
            }
            string progId;
            dynamic app = ConnectWps(out progId);
            if (app == null) { Log("[FAIL] 未连接到 WPS。"); return; }

            try
            {
                dynamic find = app.Selection.Find;
                find.ClearFormatting();
                find.Text = keyword;
                find.Forward = true;
                find.Wrap = 1; // wdFindContinue
                find.Format = false;
                find.MatchCase = false;
                find.MatchWholeWord = false;

                bool found = Convert.ToBoolean(find.Execute());
                if (found)
                {
                    try { app.ActiveWindow.ScrollIntoView(app.Selection.Range, true); } catch { }
                    try { app.Activate(); } catch { }
                    Log(string.Format("[OK] 正文/表格已定位并选中: \"{0}\" (位置 Start={1}, End={2})", keyword, app.Selection.Start, app.Selection.End));
                }
                else
                {
                    Log("[提示] 正文/表格中未找到: \"" + keyword + "\"（如果它在组合图片标注框里，请先点按钮 2 扫描图形再点按钮 7）。");
                }
            }
            catch (Exception ex)
            {
                Log("[ERROR] 查找定位异常: " + ex.Message);
            }
        }

        private void ReplaceCurrentSelection()
        {
            string rep = _txtReplace.Text;
            string progId;
            dynamic app = ConnectWps(out progId);
            if (app == null) { Log("[FAIL] 未连接到 WPS。"); return; }

            try
            {
                string before = Convert.ToString(app.Selection.Text);
                app.Selection.Text = rep;
                try { app.Activate(); } catch { }
                Log(string.Format("[OK] 已将当前选区 \"{0}\" 替换为 \"{1}\"（可按 Ctrl+Z 撤销）。", before, rep));
            }
            catch (Exception ex)
            {
                Log("[ERROR] 替换选区异常: " + ex.Message);
            }
        }

        private void LocateSelectedShape()
        {
            ShapeEntry entry = _lstShapes.SelectedItem as ShapeEntry;
            if (entry == null)
            {
                Log("[提示] 请先在上方列表中点选一个扫描到的图形/组合图标注项。");
                return;
            }
            string progId;
            dynamic app = ConnectWps(out progId);
            if (app == null) { Log("[FAIL] 未连接到 WPS。"); return; }

            try
            {
                dynamic doc = app.ActiveDocument;
                dynamic topShape;
                dynamic target = ResolveShapeByEntry(doc, entry, out topShape);

                try { app.ActiveWindow.ScrollIntoView(topShape.Anchor, true); } catch { }
                try
                {
                    target.Select();
                }
                catch
                {
                    topShape.Select();
                }
                try { app.Activate(); } catch { }
                Log("[OK] 已滚动并选中图形: " + entry.ToString());
            }
            catch (Exception ex)
            {
                Log("[ERROR] 定位组合图标注异常: " + ex.Message);
            }
        }

        private void EditSelectedShapeText()
        {
            ShapeEntry entry = _lstShapes.SelectedItem as ShapeEntry;
            if (entry == null)
            {
                Log("[提示] 请先在上方列表中点选一个组合图标注项。");
                return;
            }
            string newText = _txtReplace.Text;
            string progId;
            dynamic app = ConnectWps(out progId);
            if (app == null) { Log("[FAIL] 未连接到 WPS。"); return; }

            try
            {
                dynamic doc = app.ActiveDocument;
                dynamic topShape;
                dynamic target = ResolveShapeByEntry(doc, entry, out topShape);

                bool updated = false;
                try
                {
                    target.TextFrame.TextRange.Text = newText;
                    updated = true;
                }
                catch
                {
                    try
                    {
                        target.TextFrame2.TextRange.Text = newText;
                        updated = true;
                    }
                    catch (Exception ex2)
                    {
                        Log("[ERROR] TextFrame/TextFrame2 均无法写入: " + ex2.Message);
                    }
                }

                if (updated)
                {
                    try { app.ActiveWindow.ScrollIntoView(topShape.Anchor, true); } catch { }
                    try { app.Activate(); } catch { }
                    string oldText = entry.Text;
                    entry.Text = newText;
                    int idx = _lstShapes.SelectedIndex;
                    _lstShapes.Items[idx] = entry;
                    Log(string.Format("[OK] 组合图标注改字成功！{0}: \"{1}\" -> \"{2}\"（请看 WPS 中引线和组合结构是否完好！）", entry.PathLabel, oldText, newText));
                }
            }
            catch (Exception ex)
            {
                Log("[ERROR] 修改组合图标注异常: " + ex.Message);
            }
        }

        // ==================== Path B: WPS JSAPI Add-in Registration ====================

        private static string GetWpsJsAddonsDir()
        {
            return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "kingsoft", "wps", "jsaddons");
        }

        private void RegisterHttpAddon()
        {
            Log("---------- [方案 B · 模式 1] 启动本地服务并注册 WPS HTTP 加载项 ----------");
            if (!Directory.Exists(_addonSrcDir))
            {
                Log("[FAIL] 找不到 wps-addon 目录: " + _addonSrcDir);
                return;
            }
            try
            {
                if (_httpServer == null)
                {
                    _httpServer = new SimpleStaticHttpServer(_addonSrcDir, AddonPort, Log);
                }
                if (!_httpServer.IsRunning)
                {
                    _httpServer.Start();
                }

                // Loopback self-test
                try
                {
                    using (WebClient wc = new WebClient())
                    {
                        wc.Encoding = Encoding.UTF8;
                        string xml = wc.DownloadString(string.Format("http://127.0.0.1:{0}/ribbon.xml", AddonPort));
                        Log("[OK] 本机环回自检通过，成功获取 ribbon.xml (" + xml.Length + " 字符)。");
                    }
                }
                catch (Exception ex)
                {
                    Log("[WARN] 本机访问 127.0.0.1:" + AddonPort + " 失败（可能防火墙拦截）: " + ex.Message);
                }

                WritePublishXml(true);
                RefreshAddonStatus();
                Log("[下一步] 请保持本程序打开，然后【彻底退出所有 WPS 进程（包括右下角托盘）】再重新打开 WPS 文字！");
            }
            catch (Exception ex)
            {
                Log("[ERROR] 注册 HTTP 加载项失败: " + ex.ToString());
            }
        }

        private void RegisterOfflineFolderAddon()
        {
            Log("---------- [方案 B · 模式 2] 注册纯离线目录 WPS 加载项 ----------");
            if (!Directory.Exists(_addonSrcDir))
            {
                Log("[FAIL] 找不到 wps-addon 目录: " + _addonSrcDir);
                return;
            }
            try
            {
                string jsAddonsDir = GetWpsJsAddonsDir();
                Directory.CreateDirectory(jsAddonsDir);
                string targetFolder = Path.Combine(jsAddonsDir, AddonName + "_" + AddonVersion);
                if (Directory.Exists(targetFolder)) Directory.Delete(targetFolder, true);
                CopyDirectory(_addonSrcDir, targetFolder);
                Log("[OK] 已复制加载项文件到: " + targetFolder);

                WritePublishXml(false);
                RefreshAddonStatus();
                Log("[下一步] 请【彻底退出所有 WPS 进程（包括右下角托盘）】再重新打开 WPS 文字，查看顶部是否出现「T-Manual 验证」选项卡！");
            }
            catch (Exception ex)
            {
                Log("[ERROR] 注册离线目录加载项失败: " + ex.ToString());
            }
        }

        private void WritePublishXml(bool isHttpMode)
        {
            string jsAddonsDir = GetWpsJsAddonsDir();
            Directory.CreateDirectory(jsAddonsDir);
            string publishXmlPath = Path.Combine(jsAddonsDir, "publish.xml");
            string backupPath = Path.Combine(jsAddonsDir, "publish.xml.tmanual.bak");

            if (File.Exists(publishXmlPath) && !File.Exists(backupPath))
            {
                File.Copy(publishXmlPath, backupPath, false);
                Log("已备份原有 publish.xml -> " + backupPath);
            }

            XmlDocument doc = new XmlDocument();
            XmlElement root = null;
            if (File.Exists(publishXmlPath))
            {
                try
                {
                    doc.Load(publishXmlPath);
                    root = doc.DocumentElement;
                }
                catch
                {
                    doc = new XmlDocument();
                }
            }
            if (root == null || root.Name != "jsplugins")
            {
                doc = new XmlDocument();
                XmlDeclaration decl = doc.CreateXmlDeclaration("1.0", "UTF-8", null);
                doc.AppendChild(decl);
                root = doc.CreateElement("jsplugins");
                doc.AppendChild(root);
            }

            // Remove previous TManualPoc entries
            List<XmlNode> toRemove = new List<XmlNode>();
            foreach (XmlNode n in root.ChildNodes)
            {
                if (n.Attributes != null && n.Attributes["name"] != null && n.Attributes["name"].Value == AddonName)
                {
                    toRemove.Add(n);
                }
            }
            foreach (XmlNode n in toRemove) root.RemoveChild(n);

            if (isHttpMode)
            {
                XmlElement el = doc.CreateElement("jspluginonline");
                el.SetAttribute("name", AddonName);
                el.SetAttribute("type", "wps");
                el.SetAttribute("enable", "enable_dev");
                el.SetAttribute("install", string.Format("http://127.0.0.1:{0}", AddonPort));
                el.SetAttribute("url", string.Format("http://127.0.0.1:{0}/", AddonPort));
                el.SetAttribute("debug", "");
                root.AppendChild(el);
            }
            else
            {
                XmlElement el = doc.CreateElement("jsplugin");
                el.SetAttribute("name", AddonName);
                el.SetAttribute("type", "wps");
                el.SetAttribute("enable", "enable_dev");
                el.SetAttribute("url", "file://");
                el.SetAttribute("version", AddonVersion);
                root.AppendChild(el);
            }

            XmlWriterSettings settings = new XmlWriterSettings
            {
                Encoding = new UTF8Encoding(false),
                Indent = true
            };
            using (XmlWriter xw = XmlWriter.Create(publishXmlPath, settings))
            {
                doc.Save(xw);
            }
            Log("[OK] 已写入 publish.xml (" + (isHttpMode ? "HTTP 模式" : "离线目录模式") + "): " + publishXmlPath);
        }

        private void CleanupWpsAddon()
        {
            Log("---------- [方案 B] 清理并还原 WPS 加载项配置 ----------");
            try
            {
                if (_httpServer != null && _httpServer.IsRunning) _httpServer.Stop();

                string jsAddonsDir = GetWpsJsAddonsDir();
                string publishXmlPath = Path.Combine(jsAddonsDir, "publish.xml");
                string backupPath = Path.Combine(jsAddonsDir, "publish.xml.tmanual.bak");
                string offlineDir = Path.Combine(jsAddonsDir, AddonName + "_" + AddonVersion);

                if (Directory.Exists(offlineDir))
                {
                    Directory.Delete(offlineDir, true);
                    Log("已删除离线插件目录: " + offlineDir);
                }

                if (File.Exists(backupPath))
                {
                    File.Copy(backupPath, publishXmlPath, true);
                    File.Delete(backupPath);
                    Log("[OK] 已从备份完整还原原有的 publish.xml。");
                }
                else if (File.Exists(publishXmlPath))
                {
                    XmlDocument doc = new XmlDocument();
                    doc.Load(publishXmlPath);
                    XmlElement root = doc.DocumentElement;
                    if (root != null)
                    {
                        List<XmlNode> toRemove = new List<XmlNode>();
                        foreach (XmlNode n in root.ChildNodes)
                        {
                            if (n.Attributes != null && n.Attributes["name"] != null && n.Attributes["name"].Value == AddonName)
                                toRemove.Add(n);
                        }
                        foreach (XmlNode n in toRemove) root.RemoveChild(n);
                        if (root.ChildNodes.Count == 0)
                        {
                            File.Delete(publishXmlPath);
                            Log("[OK] 已删除仅含测试项的 publish.xml。");
                        }
                        else
                        {
                            doc.Save(publishXmlPath);
                            Log("[OK] 已从 publish.xml 移除 TManualPoc，保留原有插件。");
                        }
                    }
                }
                else
                {
                    Log("未检测到需清理的 publish.xml。");
                }
                RefreshAddonStatus();
            }
            catch (Exception ex)
            {
                Log("[ERROR] 清理异常: " + ex.Message);
            }
        }

        private void DumpWpsAddonConfigs()
        {
            Log("---------- 读取 publish.xml & oem.ini ----------");
            string publishXmlPath = Path.Combine(GetWpsJsAddonsDir(), "publish.xml");
            if (File.Exists(publishXmlPath))
            {
                Log("[publish.xml] " + publishXmlPath + "\r\n" + File.ReadAllText(publishXmlPath, Encoding.UTF8));
            }
            else
            {
                Log("[publish.xml] 不存在: " + publishXmlPath);
            }

            string oemPath = FindWpsOemIni(null);
            if (!string.IsNullOrEmpty(oemPath) && File.Exists(oemPath))
            {
                Log("[oem.ini] " + oemPath);
                InspectOemIni(oemPath);
            }
            else
            {
                Log("[oem.ini] 未定位到文件。");
            }
        }

        private void RefreshAddonStatus()
        {
            bool running = _httpServer != null && _httpServer.IsRunning;
            _lblServerStatus.Text = running
                ? string.Format("本地 HTTP 服务：运行中 (http://127.0.0.1:{0}/)", AddonPort)
                : "本地 HTTP 服务：未启动";

            string publishXmlPath = Path.Combine(GetWpsJsAddonsDir(), "publish.xml");
            if (File.Exists(publishXmlPath))
            {
                string content = File.ReadAllText(publishXmlPath, Encoding.UTF8);
                bool hasOurs = content.IndexOf(AddonName, StringComparison.OrdinalIgnoreCase) >= 0;
                _lblAddonStatus.Text = hasOurs
                    ? "publish.xml 状态：已注册 TManualPoc (" + publishXmlPath + ")"
                    : "publish.xml 状态：文件存在，但未注册 TManualPoc";
            }
            else
            {
                _lblAddonStatus.Text = "publish.xml 状态：未创建";
            }
        }

        private void SaveReportToFile()
        {
            try
            {
                Directory.CreateDirectory(_pocDataDir);
                string reportPath = Path.Combine(_pocDataDir, "poc_report_" + DateTime.Now.ToString("yyyyMMdd_HHmmss") + ".txt");
                File.WriteAllText(reportPath, _txtLog.Text, new UTF8Encoding(false));
                Log("已保存诊断报告: " + reportPath);
                MessageBox.Show("报告已保存到:\r\n" + reportPath, "保存成功");
            }
            catch (Exception ex)
            {
                MessageBox.Show("保存失败: " + ex.Message, "错误");
            }
        }

        // ==================== Utilities ====================

        private static int SafeGetInt(Func<object> getter, int fallback)
        {
            try { return Convert.ToInt32(getter()); }
            catch { return fallback; }
        }

        private static string SafeGetString(Func<object> getter, string fallback)
        {
            try
            {
                object v = getter();
                return v == null ? fallback : v.ToString();
            }
            catch { return fallback; }
        }

        private static int[] AppendInt(int[] arr, int val)
        {
            int[] next = new int[arr.Length + 1];
            Array.Copy(arr, next, arr.Length);
            next[arr.Length] = val;
            return next;
        }

        private static void CopyDirectory(string src, string dst)
        {
            Directory.CreateDirectory(dst);
            foreach (string file in Directory.GetFiles(src))
            {
                File.Copy(file, Path.Combine(dst, Path.GetFileName(file)), true);
            }
            foreach (string dir in Directory.GetDirectories(src))
            {
                CopyDirectory(dir, Path.Combine(dst, Path.GetFileName(dir)));
            }
        }

        [STAThread]
        public static void Main()
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.Run(new MainForm());
        }
    }
}
