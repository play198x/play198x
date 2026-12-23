import SwiftUI

@main
struct Play198xApp: App {
    var body: some Scene {
        DocumentGroup(viewing: RetroFile.self) { file in
            FileView(file: file.document)
        }
        .defaultSize(width: 900, height: 660)
    }
}
