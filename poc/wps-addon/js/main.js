function OnAddinLoad(ribbonUI) {
    window.ribbonUI = ribbonUI;
    try {
        console.log("[TManualPoc] OnAddinLoad OK");
    } catch (e) {}
    return true;
}

function OnAction(control) {
    var id = control && control.Id ? control.Id : "";
    if (id === "btnOpenTaskPane") {
        toggleTaskPane();
    }
    return true;
}

function resolveTaskPaneUrl() {
    try {
        if (window.location && window.location.href && window.location.href.indexOf("http") === 0) {
            return new URL("taskpane.html", window.location.href).href;
        }
    } catch (e) {}

    try {
        if (typeof wps !== "undefined" && wps.Env && typeof wps.Env.GetAppDataPath === "function") {
            var appData = wps.Env.GetAppDataPath().replace(/\\/g, "/");
            return "file:///" + appData + "/kingsoft/wps/jsaddons/TManualPoc_0.0.1/taskpane.html";
        }
    } catch (e) {}

    return "http://127.0.0.1:38890/taskpane.html";
}

function toggleTaskPane() {
    try {
        var tsId = wps.PluginStorage.getItem("tmanual_poc_tp_id");
        var pane = null;
        if (tsId) {
            try {
                pane = wps.GetTaskPane(tsId);
            } catch (e) {
                pane = null;
            }
        }
        if (!pane) {
            var url = resolveTaskPaneUrl();
            pane = wps.CreateTaskPane(url);
            wps.PluginStorage.setItem("tmanual_poc_tp_id", pane.ID);
            pane.Visible = true;
            try { pane.Width = 390; } catch (e) {}
        } else {
            pane.Visible = !pane.Visible;
        }
    } catch (err) {
        alert("打开侧边栏失败: " + (err && err.message ? err.message : err));
    }
}

window.ribbon = {
    OnAddinLoad: OnAddinLoad,
    OnAction: OnAction
};
