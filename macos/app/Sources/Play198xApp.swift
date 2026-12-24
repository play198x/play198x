import SwiftUI

@main
struct Play198xApp: App {
    @NSApplicationDelegateAdaptor private var updateWindow: UpdateWindow

    var body: some Scene {
        DocumentGroup(viewing: RetroFile.self) { file in
            FileView(file: file.document)
        }
        .defaultSize(width: 900, height: 660)
        .commands {
            CommandGroup(after: .appInfo) {
                Button("Check for Updates…") { updateWindow.check() }
                AutomaticToggle(updates: updateWindow.updates)
            }
        }
    }
}

private struct AutomaticToggle: View {
    @Bindable var updates: Updates

    var body: some View {
        Toggle("Check for Updates Automatically", isOn: $updates.isAutomatic)
    }
}
