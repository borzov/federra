#!/usr/bin/env swift
import AppKit
import CoreGraphics
import Foundation

struct Slide {
    let source: String
    let output: String
    let headline: String
    let subtitle: String
    let dark: Bool
}

let enSlides: [Slide] = [
    Slide(
        source: "media/screenshots/macos/en/chat.png",
        output: "docs/screenshots/appstore/en-US/01-native-chat.png",
        headline: "Native Matrix messaging for macOS",
        subtitle: "End-to-end encrypted chats, polls, pinned messages, custom folders, and inline voice notes",
        dark: false
    ),
    Slide(
        source: "media/screenshots/macos/en/selection.png",
        output: "docs/screenshots/appstore/en-US/02-dark-mode-selection.png",
        headline: "Refined Dark Mode & fast multi-select",
        subtitle: "Select ranges with Shift+Click to copy or delete messages with crisp contrast",
        dark: true
    ),
    Slide(
        source: "media/screenshots/macos/en/search.png",
        output: "docs/screenshots/appstore/en-US/03-global-search.png",
        headline: "Instant local search across all chats",
        subtitle: "Find conversations, people, messages, and shared files right on your Mac",
        dark: false
    ),
    Slide(
        source: "media/screenshots/macos/en/appearance.png",
        output: "docs/screenshots/appstore/en-US/04-native-settings.png",
        headline: "Designed to feel right at home",
        subtitle: "Native macOS Settings, themes, wallpapers, read receipt styles, and E2EE key backup",
        dark: false
    ),
]

let ruSlides: [Slide] = [
    Slide(
        source: "media/screenshots/macos/ru/chat.png",
        output: "docs/screenshots/appstore/ru/01-native-chat.png",
        headline: "Нативный клиент Matrix для macOS",
        subtitle: "Сквозное шифрование, опросы, закреплённые сообщения, папки и голосовые в строке ввода",
        dark: false
    ),
    Slide(
        source: "media/screenshots/macos/ru/selection.png",
        output: "docs/screenshots/appstore/ru/02-dark-mode-selection.png",
        headline: "Тёмная тема и быстрое выделение",
        subtitle: "Выбирайте диапазоны сообщений через Shift+Click для копирования или удаления",
        dark: true
    ),
    Slide(
        source: "media/screenshots/macos/ru/search.png",
        output: "docs/screenshots/appstore/ru/03-global-search.png",
        headline: "Мгновенный локальный поиск по всем чатам",
        subtitle: "Находите чаты, участников, сообщения и файлы прямо на вашем Mac",
        dark: false
    ),
    Slide(
        source: "media/screenshots/macos/ru/appearance.png",
        output: "docs/screenshots/appstore/ru/04-native-settings.png",
        headline: "Нативные настройки и оформление",
        subtitle: "Темы, обои, шрифты, стили отметок прочтения и резервное копирование ключей E2EE",
        dark: false
    ),
]

func render(_ slide: Slide) throws {
    let width = 2560
    let height = 1600
    let url = URL(fileURLWithPath: slide.output)
    try FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(),
        withIntermediateDirectories: true
    )

    guard let srgb = CGColorSpace(name: CGColorSpace.sRGB),
          let ctx = CGContext(
              data: nil,
              width: width,
              height: height,
              bitsPerComponent: 8,
              bytesPerRow: 0,
              space: srgb,
              bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
          )
    else {
        throw NSError(domain: "Compose", code: 1)
    }

    ctx.interpolationQuality = .high
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)

    // Refined Apple-style subtle vertical gradient backdrop (opaque RGB, zero alpha)
    let colors: [CGColor] = slide.dark
        ? [
            CGColor(colorSpace: srgb, components: [0.07, 0.10, 0.16, 1.0])!,
            CGColor(colorSpace: srgb, components: [0.11, 0.16, 0.25, 1.0])!,
        ]
        : [
            CGColor(colorSpace: srgb, components: [0.91, 0.95, 0.99, 1.0])!,
            CGColor(colorSpace: srgb, components: [0.97, 0.98, 1.00, 1.0])!,
        ]
    let gradient = CGGradient(colorsSpace: srgb, colors: colors as CFArray, locations: [0.0, 1.0])!
    ctx.drawLinearGradient(
        gradient,
        start: CGPoint(x: 0, y: CGFloat(height)),
        end: CGPoint(x: CGFloat(width), y: 0),
        options: []
    )

    // Draw headline & subtitle at top using AppKit NSGraphicsContext
    let nsCtx = NSGraphicsContext(cgContext: ctx, flipped: false)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = nsCtx

    let paragraph = NSMutableParagraphStyle()
    paragraph.alignment = .center
    paragraph.lineBreakMode = .byWordWrapping

    let titleColor = slide.dark
        ? NSColor(srgbRed: 0.96, green: 0.97, blue: 0.99, alpha: 1.0)
        : NSColor(srgbRed: 0.08, green: 0.11, blue: 0.16, alpha: 1.0)
    let subColor = slide.dark
        ? NSColor(srgbRed: 0.72, green: 0.78, blue: 0.87, alpha: 1.0)
        : NSColor(srgbRed: 0.32, green: 0.39, blue: 0.48, alpha: 1.0)

    let titleAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 64, weight: .bold),
        .foregroundColor: titleColor,
        .paragraphStyle: paragraph,
    ]
    let subAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 31, weight: .regular),
        .foregroundColor: subColor,
        .paragraphStyle: paragraph,
    ]

    let titleRect = NSRect(x: 120, y: CGFloat(height) - 152, width: CGFloat(width - 240), height: 84)
    (slide.headline as NSString).draw(in: titleRect, withAttributes: titleAttrs)

    let subRect = NSRect(x: 160, y: CGFloat(height) - 210, width: CGFloat(width - 320), height: 50)
    (slide.subtitle as NSString).draw(in: subRect, withAttributes: subAttrs)

    // Place native macOS window screenshot centered in the showcase area below the title
    guard let srcImage = NSImage(contentsOfFile: slide.source),
          let cgSrc = srcImage.cgImage(forProposedRect: nil, context: nil, hints: nil)
    else {
        throw NSError(domain: "Compose", code: 2)
    }

    let maxW = CGFloat(width) - 180.0
    let maxH = CGFloat(height) - 255.0
    let srcW = CGFloat(cgSrc.width)
    let srcH = CGFloat(cgSrc.height)
    let scale = min(maxW / srcW, maxH / srcH)
    let drawW = (srcW * scale).rounded()
    let drawH = (srcH * scale).rounded()
    let drawX = ((CGFloat(width) - drawW) / 2.0).rounded()
    let drawY = ((maxH - drawH) / 2.0 + 24.0).rounded()
    ctx.draw(cgSrc, in: CGRect(x: drawX, y: drawY, width: drawW, height: drawH))

    NSGraphicsContext.restoreGraphicsState()

    guard let outImage = ctx.makeImage(),
          let dest = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil)
    else {
        throw NSError(domain: "Compose", code: 3)
    }
    CGImageDestinationAddImage(dest, outImage, nil)
    guard CGImageDestinationFinalize(dest) else {
        throw NSError(domain: "Compose", code: 4)
    }
    print("Wrote \(slide.output) (\(width)x\(height))")
}

for slide in enSlides + ruSlides {
    try render(slide)
}
