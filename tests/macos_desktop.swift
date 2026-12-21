// Input and window helper for tests/macos_desktop.py.
import AppKit
import ApplicationServices

func attribute(_ element: AXUIElement, _ name: String) -> AnyObject? {
    var value: AnyObject?
    AXUIElementCopyAttributeValue(element, name as CFString, &value)
    return value
}

func find(_ element: AXUIElement, _ identifier: String) -> AXUIElement? {
    if attribute(element, "AXIdentifier") as? String == identifier { return element }
    for child in attribute(element, "AXChildren") as? [AXUIElement] ?? [] {
        if let match = find(child, identifier) { return match }
    }
    return nil
}

func key(_ code: CGKeyCode, _ flags: CGEventFlags = [], _ text: String? = nil) {
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!
        event.flags = flags
        if let text { event.keyboardSetUnicodeString(stringLength: text.utf16.count, unicodeString: Array(text.utf16)) }
        event.post(tap: .cghidEventTap)
        usleep(5_000)
    }
}

let arguments = CommandLine.arguments
switch arguments[1] {
case "windows":
    let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
    let rows = windows.map { [$0["kCGWindowOwnerName"] ?? "", $0["kCGWindowOwnerPID"] ?? 0, $0["kCGWindowName"] ?? ""] }
    print(String(data: try! JSONSerialization.data(withJSONObject: rows), encoding: .utf8)!)
case "front":
    print(NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0)
case "escape":
    key(53)
case "click":
    let at = CGPoint(x: 600, y: 107)
    for kind in [CGEventType.leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)!.post(tap: .cghidEventTap)
        usleep(50_000)
    }
case "return":
    key(36)
case "go-to":
    key(5, [.maskCommand, .maskShift])
case "type":
    for character in arguments[2] { key(0, [], String(character)) }
case "press":
    guard let button = find(AXUIElementCreateApplication(Int32(arguments[2])!), arguments[3]) else { exit(3) }
    exit(AXUIElementPerformAction(button, "AXPress" as CFString) == .success ? 0 : 4)
default:
    exit(2)
}
