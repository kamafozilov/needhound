import AppKit
func value(_ e: AXUIElement, _ n: String) -> AnyObject? {
    var v: AnyObject?
    let r = AXUIElementCopyAttributeValue(e, n as CFString, &v)
    if r != .success && ["AXWindows", "AXChildren", "AXFocusedWindow"].contains(n) { print("error", n, r.rawValue) }
    return v
}
let app = AXUIElementCreateApplication(Int32(CommandLine.arguments[1])!)
print("windows", (value(app, "AXWindows") as? [AXUIElement])?.count ?? -1, "focused", value(app, "AXFocusedWindow") != nil)
for c in (value(app, "AXChildren") as? [AXUIElement]) ?? [] {
    print(value(c, "AXRole") ?? "", value(c, "AXTitle") ?? "", (value(c, "AXChildren") as? [AXUIElement])?.count ?? 0)
}
