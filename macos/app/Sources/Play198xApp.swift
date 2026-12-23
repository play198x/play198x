import SwiftUI

@main
struct Play198xApp: App {
    var body: some Scene {
        DocumentGroup(viewing: RetroFile.self) { file in
            FileView(file: file.document)
        }
        .defaultSize(width: 800, height: 620)
    }
}
