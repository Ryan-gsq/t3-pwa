import AppKit
import CoreGraphics
import Foundation

guard CommandLine.arguments.count >= 2 else {
    fputs("Usage: swift generate-icon.swift <output.png>\n", stderr)
    exit(1)
}

let outputPath = CommandLine.arguments[1]
let size = 1024
let rect = CGRect(x: 0, y: 0, width: size, height: size)

guard let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil,
    pixelsWide: size,
    pixelsHigh: size,
    bitsPerSample: 8,
    samplesPerPixel: 4,
    hasAlpha: true,
    isPlanar: false,
    colorSpaceName: .deviceRGB,
    bytesPerRow: 0,
    bitsPerPixel: 0
) else {
    fputs("Failed to create bitmap\n", stderr)
    exit(1)
}

NSGraphicsContext.saveGraphicsState()
guard let nsCtx = NSGraphicsContext(bitmapImageRep: rep) else {
    fputs("Failed to create graphics context\n", stderr)
    exit(1)
}
NSGraphicsContext.current = nsCtx
let ctx = nsCtx.cgContext
ctx.setAllowsAntialiasing(true)
ctx.setShouldAntialias(true)

// Outer macOS icon canvas margin (~10% padding for Big Sur+ squircle)
let inset: CGFloat = 96
let iconRect = rect.insetBy(dx: inset, dy: inset)
let cornerRadius: CGFloat = 192
let roundedPath = CGPath(
    roundedRect: iconRect,
    cornerWidth: cornerRadius,
    cornerHeight: cornerRadius,
    transform: nil
)

// Drop shadow
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -18), blur: 36, color: NSColor.black.withAlphaComponent(0.45).cgColor)
ctx.addPath(roundedPath)
ctx.setFillColor(NSColor(calibratedRed: 0.09, green: 0.09, blue: 0.12, alpha: 1.0).cgColor)
ctx.fillPath()
ctx.restoreGState()

// Clip to rounded rect for background gradient & glow
ctx.saveGState()
ctx.addPath(roundedPath)
ctx.clip()

let colorSpace = CGColorSpaceCreateDeviceRGB()
let bgColors = [
    NSColor(calibratedRed: 0.14, green: 0.15, blue: 0.22, alpha: 1.0).cgColor,
    NSColor(calibratedRed: 0.06, green: 0.06, blue: 0.09, alpha: 1.0).cgColor,
] as CFArray
if let bgGrad = CGGradient(colorsSpace: colorSpace, colors: bgColors, locations: [0.0, 1.0]) {
    ctx.drawLinearGradient(
        bgGrad,
        start: CGPoint(x: iconRect.minX, y: iconRect.maxY),
        end: CGPoint(x: iconRect.maxX, y: iconRect.minY),
        options: []
    )
}

// Subtle cyan/indigo radial accent glow in top-right
let glowColors = [
    NSColor(calibratedRed: 0.22, green: 0.74, blue: 0.97, alpha: 0.34).cgColor,
    NSColor(calibratedRed: 0.39, green: 0.40, blue: 0.95, alpha: 0.14).cgColor,
    NSColor(calibratedRed: 0.06, green: 0.06, blue: 0.09, alpha: 0.0).cgColor,
] as CFArray
if let glow = CGGradient(colorsSpace: colorSpace, colors: glowColors, locations: [0.0, 0.5, 1.0]) {
    ctx.drawRadialGradient(
        glow,
        startCenter: CGPoint(x: iconRect.maxX - 140, y: iconRect.maxY - 120),
        startRadius: 10,
        endCenter: CGPoint(x: iconRect.maxX - 140, y: iconRect.maxY - 120),
        endRadius: 520,
        options: []
    )
}

// Crisp inner glass border
ctx.addPath(roundedPath)
ctx.setStrokeColor(NSColor.white.withAlphaComponent(0.18).cgColor)
ctx.setLineWidth(6)
ctx.strokePath()

// Subtle push-signal arcs in top-right corner
let arcCenter = CGPoint(x: iconRect.maxX - 145, y: iconRect.maxY - 145)
let dotRect = CGRect(x: arcCenter.x - 24, y: arcCenter.y - 24, width: 48, height: 48)
ctx.setFillColor(NSColor(calibratedRed: 0.22, green: 0.78, blue: 0.98, alpha: 1.0).cgColor)
ctx.fillEllipse(in: dotRect)

for (radius, alpha) in [(CGFloat(56), CGFloat(0.65)), (CGFloat(88), CGFloat(0.32))] {
    ctx.setStrokeColor(NSColor(calibratedRed: 0.22, green: 0.78, blue: 0.98, alpha: alpha).cgColor)
    ctx.setLineWidth(10)
    ctx.setLineCap(.round)
    ctx.addArc(center: arcCenter, radius: radius, startAngle: 0, endAngle: .pi * 2, clockwise: false)
    ctx.strokePath()
}

// Main "T3" typography
let t3Attrs: [NSAttributedString.Key: Any] = [
    .font: NSFont.systemFont(ofSize: 360, weight: .heavy),
    .foregroundColor: NSColor.white,
    .kern: -10.0,
]
let t3Str = NSAttributedString(string: "T3", attributes: t3Attrs)
let t3Size = t3Str.size()
let t3Point = CGPoint(
    x: iconRect.midX - t3Size.width / 2 - 24,
    y: iconRect.midY - 38
)
t3Str.draw(at: t3Point)

// "PWA" pill badge below T3
let pillWidth: CGFloat = 340
let pillHeight: CGFloat = 112
let pillRect = CGRect(
    x: iconRect.midX - pillWidth / 2,
    y: iconRect.minY + 128,
    width: pillWidth,
    height: pillHeight
)
let pillPath = CGPath(roundedRect: pillRect, cornerWidth: 56, cornerHeight: 56, transform: nil)
ctx.saveGState()
ctx.addPath(pillPath)
ctx.clip()
let pillColors = [
    NSColor(calibratedRed: 0.23, green: 0.51, blue: 0.96, alpha: 1.0).cgColor,
    NSColor(calibratedRed: 0.06, green: 0.72, blue: 0.85, alpha: 1.0).cgColor,
] as CFArray
if let pillGrad = CGGradient(colorsSpace: colorSpace, colors: pillColors, locations: [0.0, 1.0]) {
    ctx.drawLinearGradient(
        pillGrad,
        start: CGPoint(x: pillRect.minX, y: pillRect.midY),
        end: CGPoint(x: pillRect.maxX, y: pillRect.midY),
        options: []
    )
}
ctx.restoreGState()

let pwaAttrs: [NSAttributedString.Key: Any] = [
    .font: NSFont.systemFont(ofSize: 72, weight: .bold),
    .foregroundColor: NSColor.white,
    .kern: 8.0,
]
let pwaStr = NSAttributedString(string: "PWA", attributes: pwaAttrs)
let pwaSize = pwaStr.size()
let pwaPoint = CGPoint(
    x: pillRect.midX - pwaSize.width / 2 + 2,
    y: pillRect.midY - pwaSize.height / 2 + 2
)
pwaStr.draw(at: pwaPoint)

ctx.restoreGState()
NSGraphicsContext.restoreGraphicsState()

guard let pngData = rep.representation(using: .png, properties: [:]) else {
    fputs("Failed to encode PNG\n", stderr)
    exit(1)
}
try pngData.write(to: URL(fileURLWithPath: outputPath))
print("Generated \(outputPath)")
