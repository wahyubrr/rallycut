import AppKit

let folder = URL(fileURLWithPath: CommandLine.arguments[1])
for points in [16,32,128,256,512,144] {
    for scale in [1,2] where points != 144 || scale == 1 {
        let size = points * scale
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        let ctx = NSGraphicsContext(bitmapImageRep: bitmap)!.cgContext
        ctx.scaleBy(x: CGFloat(size)/1024, y: CGFloat(size)/1024)
        let dark = CGColor(red: 0.045, green: 0.12, blue: 0.125, alpha: 1)
        let bright = CGColor(red: 0.80, green: 0.97, blue: 0.35, alpha: 1)
        let header = points == 144
        if !header {
            ctx.addPath(CGPath(roundedRect: CGRect(x: 68, y: 68, width: 888, height: 888), cornerWidth: 205, cornerHeight: 205, transform: nil))
            ctx.clip()
            ctx.setFillColor(dark)
            ctx.fill(CGRect(x: 0,y: 0,width: 1024,height: 1024))
        }
        ctx.translateBy(x: 512, y: 512)
        ctx.rotate(by: -0.55)
        if header { ctx.scaleBy(x: 1.58, y: 1.58) }
        ctx.addEllipse(in: CGRect(x: -316, y: -316, width: 632, height: 632))
        ctx.clip()
        ctx.setFillColor(bright)
        ctx.fill(CGRect(x: -320,y: -320,width: 640,height: 640))
        ctx.setStrokeColor(dark)
        ctx.setLineWidth(42)
        if header { ctx.setBlendMode(.clear) }
        for x in [-768, 88] {
            ctx.strokeEllipse(in: CGRect(x: x,y: -340,width: 680,height: 680))
        }
        if header {
            try bitmap.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[3]))
            continue
        }
        let suffix = scale == 1 ? "" : "@2x"
        try bitmap.representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent("icon_\(points)x\(points)\(suffix).png"))
    }
}

func chunk(_ tag: String, _ payload: Data) -> Data {
    var length = UInt32(payload.count + 8).bigEndian
    return Data(tag.utf8) + withUnsafeBytes(of: &length) { Data($0) } + payload
}
var icons = Data()
for (tag, size) in [("icp4",16),("icp5",32),("icp6",64),("ic07",128),("ic08",256),("ic09",512),("ic10",1024)] {
    let suffix = size == 64 || size == 1024 ? "\(size/2)x\(size/2)@2x" : "\(size)x\(size)"
    let png = try Data(contentsOf: folder.appendingPathComponent("icon_\(suffix).png"))
    icons.append(chunk(tag, png))
}
try chunk("icns", icons).write(to: URL(fileURLWithPath: CommandLine.arguments[2]))
