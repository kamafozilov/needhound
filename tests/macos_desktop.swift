// Input and window helper for tests/macos_desktop.py.
import AppKit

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
case "return":
    key(36)
case "go-to":
    key(5, [.maskCommand, .maskShift])
case "type":
    for character in arguments[2] { key(0, [], String(character)) }
default:
    exit(2)
}
