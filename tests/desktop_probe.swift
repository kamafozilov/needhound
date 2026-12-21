import AppKit
import ApplicationServices

let arguments = CommandLine.arguments
func value(_ e: AXUIElement, _ name: String) -> AnyObject? {
    var v: AnyObject?
    let r = AXUIElementCopyAttributeValue(e, name as CFString, &v)
    if r != .success && name == "AXWindows" { print("AX error", r.rawValue) }
    return v
}
func dump(_ e: AXUIElement, _ depth: Int) {
    if depth > 7 { return }
    print(String(repeating: " ", count: depth), value(e, "AXRole") ?? "", value(e, "AXSubrole") ?? "", value(e, "AXTitle") ?? "", value(e, "AXIdentifier") ?? "")
    for c in (value(e, "AXChildren") as? [AXUIElement]) ?? [] { dump(c, depth + 1) }
}
switch arguments[1] {
case "access":
    print("AX", AXIsProcessTrusted(), "post", CGPreflightPostEventAccess(), "screen", CGPreflightScreenCaptureAccess())
case "windows":
    for w in CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]] where (w["kCGWindowLayer"] as! Int) >= 0 && (w["kCGWindowLayer"] as! Int) < 20 {
        print(w["kCGWindowOwnerName"] ?? "", w["kCGWindowOwnerPID"] ?? "", w["kCGWindowLayer"] ?? "", w["kCGWindowName"] ?? "-", (w["kCGWindowBounds"] as? NSDictionary)?.allValues ?? [])
    }
    print("front", NSWorkspace.shared.frontmostApplication?.localizedName ?? "none")
case "tree":
    let app = AXUIElementCreateApplication(Int32(arguments[2])!)
    _ = value(app, "AXWindows")
    dump(app, 0)
case "escape":
    for down in [true, false] {
        CGEvent(keyboardEventSource: nil, virtualKey: 53, keyDown: down)!.post(tap: .cghidEventTap)
    }
default: exit(2)
}
