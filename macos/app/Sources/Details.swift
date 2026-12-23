import SwiftUI

extension View {
    /// What the file says about itself, beside it, with a button to hide it.
    func details(@ViewBuilder _ details: () -> some View) -> some View {
        modifier(DetailsModifier(details: details()))
    }
}

private struct DetailsModifier<Details: View>: ViewModifier {
    let details: Details
    @AppStorage("showsDetails") private var isShown = true

    func body(content: Content) -> some View {
        content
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
