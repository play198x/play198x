import SwiftUI

@main
struct PreviewHost: App {
    var body: some Scene {
        WindowGroup {
            VStack(alignment: .leading, spacing: 12) {
                Text("Play198x Disk Preview").font(.title)
                Text("Select an Amiga .adf image in Finder and press Space.")
                Text("Finder can also show a thumbnail for a raw Spectrum .scr screen.")
                Text("If Finder does not use this preview, check Quick Look extensions in System Settings.")
                    .foregroundStyle(.secondary)
            }
            .padding(28)
            .frame(minWidth: 380, minHeight: 150)
        }
    }
}
