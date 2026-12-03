import PitboardKit
import SwiftUI

struct LimitsSettings: View {
    let model: AppModel
    @ScaledMetric(relativeTo: .body) private var shareWidth: CGFloat = 56

    nonisolated static func share(_ typed: Int, of atLimit: AtLimitShown) -> UInt8 {
        UInt8(min(max(typed, Int(atLimit.lowest)), Int(atLimit.highest)))
    }

    var body: some View {
        let atLimit = model.machine.atLimit
        let weekly = atLimit.weekly
        let warm = model.machine.warm
        let pace = model.machine.pace
        let share = Binding(
            get: { Int(atLimit.at) },
            set: {
                model.send(.setAtLimitShare(at: Self.share($0, of: atLimit)))
            })
        Form {
            Section {
                Toggle(
                    pace.title,
                    isOn: Binding(
                        get: { pace.on },
                        set: { model.send(.setShowPace(on: $0)) })
                )
                .accessibilityIdentifier("settings.showPace")
            } footer: {
                Text(pace.note).footnote()
            }
            .disabled(!pace.enabled)

            Section {
                Picker(
                    atLimit.heading,
                    selection: Binding(
                        get: { atLimit.choice },
                        set: { model.send(.setAtLimitChoice(choice: $0)) })
                ) {
                    ForEach(atLimit.choices, id: \.choice) { choice in
                        Text(choice.title).tag(choice.choice)
                    }
                }
                .accessibilityIdentifier("settings.atLimit")
                if atLimit.choice != .nothing {
                    LabeledContent(atLimit.shareLabel) {
                        HStack {
                            // The HIG pairs a stepper with a field where large changes are likely.
                            ShareField(
                                at: atLimit.at, label: atLimit.shareLabel, atLimit: atLimit,
                                width: shareWidth, identifier: "settings.atLimitShareField"
                            ) {
                                model.send(.setAtLimitShare(at: $0))
                            }
                            Stepper(
                                atLimit.shareLabel, value: share,
                                in: Int(atLimit.lowest)...Int(atLimit.highest)
                            )
                            .labelsHidden()
                            .accessibilityIdentifier("settings.atLimitShare")
                        }
                    }
                    .disabled(!atLimit.shareEnabled)
                    Toggle(
                        weekly.title,
                        isOn: Binding(
                            get: { weekly.on },
                            set: { model.send(.setWeeklyLimitEnabled(on: $0)) })
                    )
                    .disabled(!weekly.enabled)
                    .accessibilityIdentifier("settings.weeklyLimit")
                    LabeledContent(weekly.shareLabel) {
                        HStack {
                            ShareField(
                                at: weekly.at, label: weekly.shareLabel, atLimit: atLimit,
                                width: shareWidth, identifier: "settings.weeklyLimitShareField"
                            ) {
                                model.send(.setWeeklyLimitShare(at: $0))
                            }
                            Stepper(
                                weekly.shareLabel,
                                value: Binding(
                                    get: { Int(weekly.at) },
                                    set: {
                                        model.send(
                                            .setWeeklyLimitShare(
                                                at: Self.share($0, of: atLimit)))
                                    }),
                                in: Int(atLimit.lowest)...Int(atLimit.highest)
                            )
                            .labelsHidden()
                            .accessibilityIdentifier("settings.weeklyLimitShare")
                        }
                    }
                    .disabled(!weekly.shareEnabled)
                    Text(weekly.note).explanatory()
                    Picker(
                        atLimit.orderLabel,
                        selection: Binding(
                            get: { atLimit.order },
                            set: { model.send(.setOrder(order: $0)) })
                    ) {
                        ForEach(atLimit.orders, id: \.order) { order in
                            Text(order.title).tag(order.order)
                        }
                    }
                    .disabled(!atLimit.shareEnabled)
                    .accessibilityIdentifier("settings.atLimitOrder")
                }
                if let standing = atLimit.standing {
                    Text(standing)
                        .explanatory()
                        .accessibilityIdentifier("settings.autoSwitchStanding")
                }
                if let page = URL(string: atLimit.terms.link) {
                    Link(atLimit.terms.linkTitle, destination: page)
                        .accessibilityIdentifier("settings.terms")
                }
            } footer: {
                if let note = atLimit.note { Text(note).footnote() }
            }
            .disabled(!atLimit.enabled)

            // The HIG's lists and tables: "People appreciate being able to reorder a list."
            ForEach(Array(atLimit.listed.enumerated()), id: \.offset) { _, group in
                Section {
                    ForEach(group.accounts, id: \.qualified) { account in
                        OrderedRow(account: account, model: model)
                    }
                } header: {
                    if let heading = group.heading { Text(heading) }
                }
                .disabled(!atLimit.enabled)
            }

            Section {
                DatePicker(
                    words.settings.from,
                    selection: timeOfDay(warm.from) {
                        model.send(.setWarmRange(from: $0, to: warm.to))
                    },
                    displayedComponents: .hourAndMinute
                )
                .accessibilityIdentifier("settings.warmFrom")
                DatePicker(
                    words.settings.to,
                    selection: timeOfDay(warm.to) {
                        model.send(.setWarmRange(from: warm.from, to: $0))
                    },
                    displayedComponents: .hourAndMinute
                )
                .accessibilityIdentifier("settings.warmTo")
                if let none = warm.noneEnrolled {
                    Text(none).explanatory()
                }
                ForEach(warm.accounts, id: \.qualified) { account in
                    Toggle(
                        isOn: Binding(
                            get: { account.on },
                            set: { model.send(.setWarm(account: account.account, on: $0)) })
                    ) {
                        Text(account.title)
                        if let standing = account.standing {
                            Text(standing)
                        }
                    }
                    .accessibilityIdentifier("settings.warm.\(account.qualified)")
                }
                if let standing = warm.standing {
                    Text(standing)
                        .explanatory()
                        .accessibilityIdentifier("settings.warmStanding")
                }
            } header: {
                Text(warm.title)
            } footer: {
                Text(warm.note).footnote()
            }
            .disabled(!warm.enabled)
        }
        .formStyle(.grouped)
    }
}

// An account in the order In Your Order tries them, with the buttons that move it a place. Each
// button is a symbol, so its words are its tooltip and its name for VoiceOver.
private struct OrderedRow: View {
    let account: OrderedAccount
    let model: AppModel

    var body: some View {
        LabeledContent(account.title) {
            HStack {
                move(account.up, symbol: "arrow.up", label: account.upLabel, way: "up")
                move(account.down, symbol: "arrow.down", label: account.downLabel, way: "down")
            }
            .buttonStyle(.borderless)
        }
        .accessibilityIdentifier("settings.order.\(account.qualified)")
    }

    private func move(_ intent: Intent?, symbol: String, label: String, way: String)
        -> some View
    {
        Button(label, systemImage: symbol) {
            if let intent { model.send(intent) }
        }
        .labelStyle(.iconOnly)
        .help(label)
        .disabled(intent == nil)
        .accessibilityIdentifier("settings.order.\(account.qualified).\(way)")
    }
}

// Sent on Return or as focus leaves: a share clamped at each key left "120" in the field over 99.
private struct ShareField: View {
    let at: UInt8
    let label: String
    let atLimit: AtLimitShown
    let width: CGFloat
    let identifier: String
    let send: (UInt8) -> Void
    @State private var typed = 0
    @FocusState private var editing: Bool

    var body: some View {
        TextField(label, value: $typed, format: .percent)
            .labelsHidden()
            .textFieldStyle(.roundedBorder)
            .multilineTextAlignment(.trailing)
            .frame(width: width)
            .focused($editing)
            .onSubmit(take)
            .onChange(of: editing) {
                if !editing { take() }
            }
            .onChange(of: at, initial: true) {
                if !editing { typed = Int(at) }
            }
            .accessibilityIdentifier(identifier)
    }

    private func take() {
        let share = LimitsSettings.share(typed, of: atLimit)
        typed = Int(share)
        send(share)
    }
}

@MainActor
private func timeOfDay(
    _ minutes: UInt16, set: @escaping @MainActor @Sendable (UInt16) -> Void
) -> Binding<Date> {
    Binding(
        get: {
            // 24:00, the end of a day, shows as midnight.
            let minutes = Int(minutes) % (24 * 60)
            return Calendar.current.date(
                bySettingHour: minutes / 60, minute: minutes % 60, second: 0, of: .now) ?? .now
        },
        set: { date in
            let parts = Calendar.current.dateComponents([.hour, .minute], from: date)
            let picked = (parts.hour ?? 0) * 60 + (parts.minute ?? 0)
            set(UInt16(picked))
        })
}
