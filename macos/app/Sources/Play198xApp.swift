import SwiftUI

@main
struct Play198xApp: App {
    var body: some Scene {
        DocumentGroup(viewing: RetroFile.self) { file in
            FileView(file: file.document)
        }
        .defaultSize(width: 520, height: 620)
    }
}
