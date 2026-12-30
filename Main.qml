import QtQuick
import qs.sdk

PluginMain {
    id: root
    property var docks: []
    property var bars: []
    property var job: null
    readonly property bool networkAllowed: !!plugin && plugin.permissions.has("network")

    onNetworkAllowedChanged: {
        if (networkAllowed || !plugin) return
        if (job && job.running) job.stop()
        job = null
        // Playback can outlive the popup. Stop it over its local socket.
        if (plugin.permissions.has("exec"))
            plugin.exec(["python3", "-I", plugin.path + "/stop_playback.py"])
    }

    function toggle(screen, edge, x, y, page) {
        if (job && job.running) {
            job.stop()
            job = null
            return
        }
        if (!networkAllowed) {
            plugin.notify("RIZE", plugin.t("network_required"))
            return
        }
        if (!screen) return
        const gap = 10
        const size = 384
        const left = edge === "left" ? x + gap : edge === "right" ? x - size - gap : x - size / 2
        const top = edge === "top" ? y + gap : edge === "bottom" ? y - size - gap : y - size / 2
        const px = Math.round(Math.max(4, Math.min(left, screen.width - size - 4)))
        const py = Math.round(Math.max(4, Math.min(top, screen.height - size - 4)))
        job = plugin.run(["sh", plugin.path + "/launch", screen.name, String(px), String(py), page, plugin.permissions.has("clipboard") ? "allow" : "deny"], {
            onExit: (code, out, err) => {
                root.job = null
                if (code === 127) root.plugin.notify("RIZE", root.plugin.t("missing"))
                else if (code !== 0) root.plugin.log.warn("RIZE: " + code + " " + err.slice(0, 240))
            }
        })
    }

    Ipc {
        function toggleBar(output: string): string {
            for (let bar of root.bars) {
                if (bar && !bar.isPreview && bar.barWindow && bar.barWindow.screen.name === output) {
                    bar.open("search")
                    return "ok"
                }
            }
            return "bar unavailable"
        }
        function toggleDock(output: string): string {
            for (let dock of root.docks) {
                const anchor = dock.anchor()
                if (anchor && anchor.screen.name === output) {
                    dock.open("search")
                    return "ok"
                }
            }
            return "dock unavailable"
        }
    }
}
