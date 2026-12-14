(function () {
    var scannedShapes = [];
    var savedFragPath = "";

    function getApp() {
        if (typeof wps !== "undefined" && wps.WpsApplication) {
            return wps.WpsApplication();
        }
        if (typeof Application !== "undefined") {
            return Application;
        }
        if (typeof window.Application !== "undefined") {
            return window.Application;
        }
        return null;
    }

    function log(msg) {
        var el = document.getElementById("log");
        var now = new Date();
        var ts = ("0" + now.getHours()).slice(-2) + ":" +
                 ("0" + now.getMinutes()).slice(-2) + ":" +
                 ("0" + now.getSeconds()).slice(-2);
        el.value += "[" + ts + "] " + msg + "\n";
        el.scrollTop = el.scrollHeight;
    }

    function safeReadShapeText(shp) {
        try {
            if (shp.TextFrame && shp.TextFrame.HasText) {
                var t = String(shp.TextFrame.TextRange.Text || "").replace(/[\r\n\u0007]+$/g, "");
                if (t.length > 0) return t;
            }
        } catch (e) {}
        try {
            if (shp.TextFrame2 && shp.TextFrame2.HasText) {
                var t2 = String(shp.TextFrame2.TextRange.Text || "").replace(/[\r\n\u0007]+$/g, "");
                if (t2.length > 0) return t2;
            }
        } catch (e) {}
        return null;
    }

    function addShapeItem(label, name, topIdx, groupPath, text) {
        var entry = {
            label: label,
            name: name,
            topIdx: topIdx,
            groupPath: groupPath,
            text: text
        };
        scannedShapes.push(entry);
        var sel = document.getElementById("shapeList");
        var opt = document.createElement("option");
        opt.value = String(scannedShapes.length - 1);
        opt.text = label + " | [" + name + "] | \"" + text.slice(0, 30) + "\"";
        sel.appendChild(opt);
        log("  [标注] " + opt.text);
    }

    function scanGroup(groupShp, topIdx, parentPath, prefix) {
        var count = 0;
        try { count = groupShp.GroupItems.Count; } catch (e) { count = 0; }
        log("  " + prefix + " 子元素数: " + count);
        for (var j = 1; j <= count; j++) {
            try {
                var child = groupShp.GroupItems.Item(j);
                var cType = child.Type;
                var cName = child.Name || ("Item#" + j);
                var curPath = parentPath.concat([j]);
                var curLabel = prefix + "->子项#" + j;
                if (cType === 6) {
                    scanGroup(child, topIdx, curPath, curLabel + "(嵌套组合)");
                } else {
                    var txt = safeReadShapeText(child);
                    if (txt !== null) addShapeItem(curLabel, cName, topIdx, curPath, txt);
                }
            } catch (e) {
                log("  读取子项#" + j + "异常: " + e.message);
            }
        }
    }

    function resolveShape(doc, entry) {
        var topShape = doc.Shapes.Item(entry.topIdx);
        var cur = topShape;
        for (var i = 0; i < entry.groupPath.length; i++) {
            var idx = entry.groupPath[i];
            if (cur.Type === 20) cur = cur.CanvasItems.Item(idx);
            else cur = cur.GroupItems.Item(idx);
        }
        return { topShape: topShape, target: cur };
    }

    function onDocInfo() {
        log("--- [1] JSAPI 读取当前文档 ---");
        var app = getApp();
        if (!app) { log("[FAIL] 未获取到 WPS Application 对象"); return; }
        try {
            var doc = app.ActiveDocument;
            log("[OK] WPS原生JSAPI运行正常！");
            log("文档名: " + doc.Name);
            log("路径: " + doc.FullName);
            log("表格数: " + doc.Tables.Count + ", 嵌入式图: " + doc.InlineShapes.Count + ", 浮动/组合图形: " + doc.Shapes.Count);
        } catch (e) {
            log("[ERROR] " + e.message);
        }
    }

    function onScanShapes() {
        log("--- [2] 扫描浮动图形 & 组合图片标注 ---");
        scannedShapes = [];
        document.getElementById("shapeList").innerHTML = "";
        var app = getApp();
        if (!app) { log("[FAIL] 未获取到 Application"); return; }
        try {
            var doc = app.ActiveDocument;
            var count = doc.Shapes.Count;
            log("顶级 Shapes 数: " + count);
            for (var i = 1; i <= count; i++) {
                var shp = doc.Shapes.Item(i);
                var sType = shp.Type;
                var sName = shp.Name || ("Shape#" + i);
                if (sType === 6) {
                    log("发现组合图 Shape[" + i + "] " + sName);
                    scanGroup(shp, i, [], "组合图#" + i);
                } else if (sType === 20) {
                    var cc = shp.CanvasItems.Count;
                    log("发现画布 Shape[" + i + "] 子项=" + cc);
                    for (var c = 1; c <= cc; c++) {
                        var ci = shp.CanvasItems.Item(c);
                        var ct = safeReadShapeText(ci);
                        if (ct !== null) addShapeItem("画布#" + i + "->子项#" + c, ci.Name || ("C#" + c), i, [c], ct);
                    }
                } else {
                    var txt = safeReadShapeText(shp);
                    if (txt !== null) addShapeItem("浮动图形#" + i, sName, i, [], txt);
                }
            }
            log("[OK] 扫描完毕，共找到含文字标注 " + scannedShapes.length + " 项。");
        } catch (e) {
            log("[ERROR] " + e.message);
        }
    }

    function onExtract() {
        log("--- [3] 提取当前选区为片段 (.docx) ---");
        var app = getApp();
        if (!app) { log("[FAIL] 未获取到 Application"); return; }
        try {
            var srcDoc = app.ActiveDocument;
            app.Selection.Copy();
            var tempDir = (typeof wps !== "undefined" && wps.Env && wps.Env.GetTempPath)
                ? wps.Env.GetTempPath()
                : "C:\\Windows\\Temp";
            savedFragPath = tempDir.replace(/[\\/]+$/, "") + "\\tmanual_jsapi_frag.docx";

            var tmpDoc = app.Documents.Add();
            tmpDoc.Range().Paste();
            try {
                tmpDoc.SaveAs2(savedFragPath, 16);
            } catch (e) {
                tmpDoc.SaveAs(savedFragPath, 16);
            }
            tmpDoc.Close(0);
            try { srcDoc.Activate(); } catch (e) {}
            log("[OK] 已提取到: " + savedFragPath);
            log("请在 WPS 文档空白处点一下光标，然后点击「4. 插入片段到光标」。");
        } catch (e) {
            log("[ERROR] 提取失败: " + e.message);
        }
    }

    function onInsert() {
        log("--- [4] 插入片段到光标处 ---");
        if (!savedFragPath) { log("[提示] 请先点击「3. 提取选区为片段」。"); return; }
        var app = getApp();
        if (!app) { log("[FAIL] 未获取到 Application"); return; }
        try {
            app.Selection.InsertFile(savedFragPath);
            log("[OK] InsertFile 执行成功！请检查表格与组合图标注是否 100% 保真。");
        } catch (e) {
            log("[ERROR] InsertFile 失败: " + e.message);
        }
    }

    function onFindBody() {
        var kw = document.getElementById("txtFind").value;
        var app = getApp();
        if (!app || !kw) return;
        try {
            var find = app.Selection.Find;
            find.ClearFormatting();
            find.Text = kw;
            find.Forward = true;
            find.Wrap = 1;
            var ok = find.Execute();
            if (ok) {
                try { app.ActiveWindow.ScrollIntoView(app.Selection.Range, true); } catch (e) {}
                log("[OK] 正文/表格已定位: \"" + kw + "\"");
            } else {
                log("[提示] 正文/表格未找到: \"" + kw + "\"");
            }
        } catch (e) {
            log("[ERROR] 定位失败: " + e.message);
        }
    }

    function onLocateShape() {
        var sel = document.getElementById("shapeList");
        if (sel.selectedIndex < 0) { log("[提示] 请先在列表中选中一个标注项。"); return; }
        var entry = scannedShapes[Number(sel.value)];
        var app = getApp();
        try {
            var res = resolveShape(app.ActiveDocument, entry);
            try { app.ActiveWindow.ScrollIntoView(res.topShape.Anchor, true); } catch (e) {}
            try { res.target.Select(); } catch (e) { res.topShape.Select(); }
            log("[OK] 已定位标注: " + entry.label);
        } catch (e) {
            log("[ERROR] 定位标注失败: " + e.message);
        }
    }

    function onEditShape() {
        var sel = document.getElementById("shapeList");
        if (sel.selectedIndex < 0) { log("[提示] 请先在列表中选中一个标注项。"); return; }
        var idx = Number(sel.value);
        var entry = scannedShapes[idx];
        var newVal = document.getElementById("txtReplace").value;
        var app = getApp();
        try {
            var res = resolveShape(app.ActiveDocument, entry);
            try {
                res.target.TextFrame.TextRange.Text = newVal;
            } catch (e) {
                res.target.TextFrame2.TextRange.Text = newVal;
            }
            var oldVal = entry.text;
            entry.text = newVal;
            sel.options[sel.selectedIndex].text = entry.label + " | [" + entry.name + "] | \"" + newVal + "\"";
            log("[OK] 组合图标注改字成功: \"" + oldVal + "\" -> \"" + newVal + "\"");
        } catch (e) {
            log("[ERROR] 改字失败: " + e.message);
        }
    }

    window.onload = function () {
        document.getElementById("btnDocInfo").onclick = onDocInfo;
        document.getElementById("btnScanShapes").onclick = onScanShapes;
        document.getElementById("btnExtract").onclick = onExtract;
        document.getElementById("btnInsert").onclick = onInsert;
        document.getElementById("btnFindBody").onclick = onFindBody;
        document.getElementById("btnLocateShape").onclick = onLocateShape;
        document.getElementById("btnEditShape").onclick = onEditShape;
        document.getElementById("btnClearLog").onclick = function () { document.getElementById("log").value = ""; };
        document.getElementById("btnCopyLog").onclick = function () {
            var el = document.getElementById("log");
            el.select();
            document.execCommand("copy");
            alert("侧边栏日志已复制！");
        };
        log("T-Manual 原生侧边栏已就绪（URL: " + window.location.href + "）");
    };
})();
