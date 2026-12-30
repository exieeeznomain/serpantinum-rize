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
    function anchor() {
        let container = parent
        while (container && !container.dockWindow) container = container.parent
        if (!container) return null
        const dock = container.dockWindow
        const screen = dock.screen
        const button = buttonIn(container)
        if (!screen || !button) return null
        const pos = button.mapToItem(null, button.width / 2, button.height / 2)
        const dist = dock.barOffset + dock.effectiveMargin + container.fullThickness + dock.s(6)
        const edge = dock.dockPosition
        return {screen: screen, edge: edge,
            x: edge === "left" ? dist : edge === "right" ? screen.width - dist : pos.x,
            y: edge === "top" ? dist : edge === "bottom" ? screen.height - dist : pos.y}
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
