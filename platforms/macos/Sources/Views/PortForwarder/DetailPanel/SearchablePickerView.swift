import SwiftUI

struct SearchablePickerView: View {
    let items: [String]
    let selection: String
    let isLoading: Bool
    let placeholder: String
    let onSelect: (String) -> Void
    let onRefresh: () -> Void

    @State private var searchText = ""
    @FocusState private var isSearchFocused: Bool

    private var filteredItems: [String] {
        if searchText.isEmpty {
            return items
        }
        return items.filter { $0.localizedCaseInsensitiveContains(searchText) }
    }

    var body: some View {
        VStack(spacing: 0) {
            // Search field
            HStack(spacing: Spacing.md) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                TextField(placeholder, text: $searchText)
                    .textFieldStyle(.plain)
                    .focused($isSearchFocused)
                if !searchText.isEmpty {
                    Button {
                        searchText = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(Spacing.md)
            .background(Theme.Colors.surfaceCard)

            Divider()

            // List
            if isLoading {
                HStack {
                    Spacer()
                    ProgressView()
                        .controlSize(.small)
                    Text("Loading...")
                        .foregroundStyle(.secondary)
                    Spacer()
                }
                .padding()
            } else if filteredItems.isEmpty {
                VStack(spacing: Spacing.md) {
                    if items.isEmpty {
                        Text("No items")
                            .foregroundStyle(.secondary)
                        Button("Refresh") { onRefresh() }
                            .buttonStyle(.bordered)
                    } else {
                        Text("No matches")
                            .foregroundStyle(.secondary)
                    }
                }
                .padding()
            } else {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(filteredItems, id: \.self) { item in
                            Button {
                                onSelect(item)
                            } label: {
                                HStack {
                                    if item == selection {
                                        Image(systemName: "checkmark")
                                            .foregroundStyle(Theme.Colors.info)
                                            .frame(width: 16)
                                    } else {
                                        Color.clear.frame(width: 16)
                                    }
                                    Text(item)
                                        .font(.system(.body, design: .monospaced))
                                    Spacer()
                                }
                                .padding(.horizontal, 10)
                                .padding(.vertical, Spacing.sm)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .background(item == selection ? Color.accentColor.opacity(0.1) : Color.clear)
                        }
                    }
                }
                .frame(maxHeight: 200)
            }

            Divider()

            // Refresh button
            Button {
                onRefresh()
            } label: {
                HStack {
                    Image(systemName: "arrow.clockwise")
                    Text("Refresh")
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, Spacing.sm)
            }
            .buttonStyle(.plain)
            .background(Theme.Colors.surfaceCard)
        }
        .frame(width: 220)
        .onAppear {
            isSearchFocused = true
        }
    }
}
