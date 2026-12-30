import QtQuick
import qs.sdk

DockItem {
    id: root
    image: Qt.resolvedUrl("rize.png")
    running: plugin && plugin.main && !!plugin.main.job
    Component.onCompleted: plugin.main.docks = plugin.main.docks.concat([root])
    Component.onDestruction: {
        if (plugin && plugin.main) plugin.main.docks = plugin.main.docks.filter(d => d !== root)
    }

    // DockItem is a nonvisual loader. The actual button is a delegate in the dock layout.
    function buttonIn(item) {
        if (item.part === root) return item
        for (let child of item.children) {
            const button = buttonIn(child)
            if (button) return button
        }
        return null
    }
    // SDK 1 has no dock anchor. Use exact placement only on compatible layouts.
    function layoutAnchor() {
        let container = parent
        while (container && !container.dockWindow) container = container.parent
        if (!container) return null
        const dock = container.dockWindow
        const screen = dock.screen
        const button = buttonIn(container)
        if (!screen || !button || typeof dock.s !== "function") return null
        const pos = button.mapToItem(null, button.width / 2, button.height / 2)
        const dist = dock.barOffset + dock.effectiveMargin + container.fullThickness + dock.s(6)
        const edge = dock.dockPosition
        if (!Number.isFinite(dist) || !["left", "right", "top", "bottom"].includes(edge)) return null
        return {screen: screen, edge: edge,
            x: edge === "left" ? dist : edge === "right" ? screen.width - dist : pos.x,
            y: edge === "top" ? dist : edge === "bottom" ? screen.height - dist : pos.y}
    }
    function anchor() {
        const exact = layoutAnchor()
        if (exact) return exact
        const screen = plugin.shell.focusedScreen
        return screen ? {screen: screen, edge: "bottom", x: screen.width / 2, y: screen.height - 80} : null
    }
    function open(page) {
        const a = anchor()
        if (a) plugin.main.toggle(a.screen, a.edge, a.x, a.y, page)
        else plugin.log.warn("Dock anchor unavailable")
    }
    onClicked: open("search")
    onRightClicked: open("library")
    onMiddleClicked: open("playing")
}
