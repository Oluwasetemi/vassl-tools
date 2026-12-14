#!/usr/bin/env swift
// Exports every app icon from the SVG layers in crates/desktop/assets/icon-source.
// Run through script/make-icons.sh, from the repository root; the results are committed.
import AppKit
import SwiftUI

let assets = URL(fileURLWithPath: "crates/desktop/assets")
let out = URL(fileURLWithPath: CommandLine.arguments[1])

func layer(_ name: String) -> NSImage {
    let url = assets.appendingPathComponent("icon-source/\(name).svg")
    guard let image = NSImage(contentsOf: url) else { fatalError("cannot read \(url.path)") }
    return image
}

let background = layer("background")
let wedge = layer("wedge")
let lens = layer("lens")
let smallLens = layer("lens-small")

/// A square PNG, `pixels` wide, drawn by `draw` in a context of that size.
func png(_ pixels: Int, _ draw: (CGContext, CGFloat) -> Void) -> Data {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)!
    let context = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.current = context
    context.imageInterpolation = .high
    draw(context.cgContext, CGFloat(pixels))
    context.flushGraphics()
    return rep.representation(using: .png, properties: [:])!
}

/// The finished icon on a rounded tile. `margin` and `radius` are in 1024ths of the canvas.
/// `simple` picks the lens with fewer details, for where the icon is shown small.
func tile(
    _ pixels: Int, margin: CGFloat, radius: CGFloat, shadow: Bool, simple: Bool? = nil
) -> Data {
    let simple = simple ?? (pixels <= 32)
    return png(pixels) { context, size in
        let unit = size / 1024
        let rect = CGRect(x: 0, y: 0, width: size, height: size)
            .insetBy(dx: margin * unit, dy: margin * unit)
        let shape = SwiftUI.Path(
            roundedRect: rect, cornerRadius: radius * unit, style: .continuous
        ).cgPath
        if shadow {
            context.saveGState()
            context.setShadow(
                offset: CGSize(width: 0, height: -10 * unit), blur: 24 * unit,
                color: CGColor(gray: 0, alpha: 0.3))
            context.addPath(shape)
            context.setFillColor(CGColor(srgbRed: 0.04, green: 0.07, blue: 0.31, alpha: 1))
            context.fillPath()
            context.restoreGState()
        }
        context.addPath(shape)
        context.clip()
        for image in [background, wedge, simple ? smallLens : lens] {
            image.draw(in: rect)
        }
    }
}

func write(_ data: Data, _ url: URL) {
    try! FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try! data.write(to: url)
}

// macOS 15 and earlier draw the .icns as it is, so it carries Apple's shape and margins itself.
for points in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let suffix = scale == 2 ? "@2x" : ""
        write(
            tile(points * scale, margin: 100, radius: 185, shadow: true),
            out.appendingPathComponent("vassl-tools.iconset/icon_\(points)x\(points)\(suffix).png"))
    }
}

// macOS 26 and later build the icon from layers and apply their own shape and material.
for (name, image) in [("wedge", wedge), ("lens", lens)] {
    write(
        png(1024) { _, size in image.draw(in: CGRect(x: 0, y: 0, width: size, height: size)) },
        assets.appendingPathComponent("AppIcon.icon/Assets/\(name).png"))
}

write(tile(1024, margin: 100, radius: 185, shadow: true), assets.appendingPathComponent("app-icon.png"))

// The sidebar shows the mark 30 points wide: 60 pixels is exact on a 2x display.
write(
    tile(60, margin: 0, radius: 230, shadow: false, simple: true),
    URL(fileURLWithPath: "crates/ui/assets/logo-mark.png"))

// Windows draws no shape or margin of its own. An .ico is a small directory followed by PNGs.
let sizes = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256]
let images = sizes.map { tile($0, margin: $0 <= 32 ? 0 : 32, radius: 190, shadow: false) }
var ico = Data()
func append<T: FixedWidthInteger>(_ value: T) {
    withUnsafeBytes(of: value.littleEndian) { ico.append(contentsOf: $0) }
}
append(UInt16(0))
append(UInt16(1))
append(UInt16(sizes.count))
var offset = 6 + 16 * sizes.count
for (size, image) in zip(sizes, images) {
    ico.append(contentsOf: [UInt8(size % 256), UInt8(size % 256), 0, 0])
    append(UInt16(1))
    append(UInt16(32))
    append(UInt32(image.count))
    append(UInt32(offset))
    offset += image.count
}
images.forEach { ico.append($0) }
write(ico, assets.appendingPathComponent("icons/vassl-tools.ico"))
print("wrote the iconset, .ico, icon layers, app-icon.png and the sidebar mark")
