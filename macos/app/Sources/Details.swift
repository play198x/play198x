import SwiftUI

extension View {
    /// What the file says about itself, beside it, with a button to hide it.
    func details(@ViewBuilder _ details: () -> some View) -> some View {
        WithDetails(content: self, details: details())
    }
}

private struct WithDetails<Content: View, Details: View>: View {
    let content: Content
    let details: Details
    @AppStorage("showsDetails") private var isShown = true

    var body: some View {
        content
            // Between a list and the details there can be less room than the
            // content asks for. AppKit then lays out for ever and crashes.
            .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
            .inspector(isPresented: $isShown) {
                details.inspectorColumnWidth(min: 220, ideal: 240, max: 360)
            }
            .toolbar {
                Button {
                    isShown.toggle()
                } label: {
                    Label(isShown ? "Hide Details" : "Show Details", systemImage: "sidebar.trailing")
                }
                .keyboardShortcut("i")
                .help(isShown ? "Hide the details (Command-I)" : "Show the details (Command-I)")
            }
    }
}
