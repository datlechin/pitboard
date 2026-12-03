//! Limits: what Pitboard does once a limit of the account in use reaches a share, the share, which
//! account goes first, and whether Anthropic's and OpenAI's terms allow it; then the warm-up's
//! hours and each Claude Code account's switch.
//!
//! libadwaita 1.7 has no time picker, so each of the warm-up's hours is a spin row over the
//! minutes of the day, a quarter of an hour a step, which says its time as the person's clock
//! does and takes no typing: it is turned, as its arrows and keys turn it. Midnight ends a day
//! as a clock shows it, 00:00, which the model reads as the day's end.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use pitboard_model::{AtLimit, Front, Intent, MachineShown, OrderedAccount};

use super::{Preferences, escaped, say};

const DAY: u16 = 24 * 60;

pub(super) fn follow(preferences: &Preferences) {
    let imp = preferences.imp();
    let words = pitboard_model::app_words(Front::Gnome).settings;
    imp.warm_from.set_title(&words.from);
    imp.warm_to.set_title(&words.to);
    let weak = preferences.downgrade();
    imp.show_pace.connect_active_notify(move |row| {
        if let Some(preferences) = weak.upgrade()
            && let Some(machine) = preferences.machine()
            && machine.pace.enabled
            && row.is_active() != machine.pace.on
        {
            preferences.host().send(Intent::SetShowPace {
                on: row.is_active(),
            });
        }
    });
    let weak = preferences.downgrade();
    imp.at_limit.connect_selected_notify(move |_| {
        if let Some(preferences) = weak.upgrade() {
            chosen(&preferences, false);
        }
    });
    for share in [&imp.share, &imp.weekly_share] {
        share.connect_output(|row| {
            row.set_text(&format!("{}%", row.value()));
            true
        });
        share.connect_input(|row| {
            let typed = row.text();
            let typed = typed.trim().trim_end_matches('%').trim_end();
            Some(typed.parse::<f64>().map_err(|_| ()))
        });
    }
    let weak = preferences.downgrade();
    imp.share.connect_value_notify(move |_| {
        if let Some(preferences) = weak.upgrade() {
            chosen(&preferences, true);
        }
    });
    let weak = preferences.downgrade();
    imp.weekly_limit.connect_active_notify(move |_| {
        if let Some(preferences) = weak.upgrade() {
            weekly_chosen(&preferences, false);
        }
    });
    let weak = preferences.downgrade();
    imp.weekly_share.connect_value_notify(move |_| {
        if let Some(preferences) = weak.upgrade() {
            weekly_chosen(&preferences, true);
        }
    });
    let weak = preferences.downgrade();
    imp.order.connect_selected_notify(move |_| {
        if let Some(preferences) = weak.upgrade() {
            ordered(&preferences);
        }
    });
    let weak = preferences.downgrade();
    imp.terms.connect_activated(move |row| {
        let (Some(preferences), Some(window)) =
            (weak.upgrade(), row.root().and_downcast::<gtk::Window>())
        else {
            return;
        };
        if let Some(shown) = preferences.imp().shown.borrow().as_ref() {
            preferences
                .host()
                .open(&shown.machine.at_limit.terms.link, &window);
        }
    });
    let clock = preferences.host().local_time();
    for hour in [&imp.warm_from, &imp.warm_to] {
        let clock = clock.clone();
        hour.connect_output(move |row| {
            let minutes = row.value() as u16 % DAY;
            // A clock that cannot say the time leaves the minutes said as they are.
            if let Ok(said) = clock.time_of_day(minutes) {
                row.set_text(&said);
            }
            true
        });
        // Nothing is typed in it, so what it says is its own value.
        hour.connect_input(|row| Some(Ok(row.value())));
        let weak = preferences.downgrade();
        hour.connect_value_notify(move |_| {
            if let Some(preferences) = weak.upgrade() {
                ranged(&preferences);
            }
        });
    }
}

pub(super) fn show(preferences: &Preferences, machine: &MachineShown) {
    let imp = preferences.imp();
    imp.show_pace.set_title(&machine.pace.title);
    imp.show_pace.set_subtitle(&machine.pace.note);
    imp.show_pace.set_sensitive(machine.pace.enabled);
    imp.show_pace.set_active(machine.pace.on);
    let at_limit = &machine.at_limit;
    imp.at_limit_group
        .set_title(&glib::markup_escape_text(&at_limit.title));
    imp.at_limit_group
        .set_description(escaped(at_limit.note.as_deref()).as_deref());
    imp.at_limit_group.set_sensitive(at_limit.enabled);
    imp.at_limit.set_title(&at_limit.heading);
    let choices = at_limit.choices.iter();
    listed(
        &imp.at_limit,
        choices.clone().map(|choice| choice.title.as_str()),
        choices
            .clone()
            .position(|choice| choice.choice == at_limit.choice),
    );
    imp.at_limit
        .set_subtitle(at_limit.standing.as_deref().unwrap_or_default());
    imp.share.set_title(&at_limit.share_label);
    imp.share.set_subtitle(&at_limit.share_range);
    imp.share
        .set_range(f64::from(at_limit.lowest), f64::from(at_limit.highest));
    imp.share.set_value(f64::from(at_limit.at));
    imp.share
        .upcast_ref::<gtk::Widget>()
        .update_property(&[gtk::accessible::Property::Label(&at_limit.at_label)]);
    imp.share.set_visible(at_limit.choice != AtLimit::Nothing);
    imp.share.set_sensitive(at_limit.share_enabled);
    let weekly = &at_limit.weekly;
    imp.weekly_limit.set_title(&weekly.title);
    imp.weekly_limit.set_subtitle(&weekly.note);
    imp.weekly_limit.set_active(weekly.on);
    imp.weekly_limit
        .set_visible(at_limit.choice != AtLimit::Nothing);
    imp.weekly_limit.set_sensitive(weekly.enabled);
    imp.weekly_share.set_title(&weekly.share_label);
    imp.weekly_share.set_subtitle(&weekly.range);
    imp.weekly_share
        .set_range(f64::from(at_limit.lowest), f64::from(at_limit.highest));
    imp.weekly_share.set_value(f64::from(weekly.at));
    imp.weekly_share
        .upcast_ref::<gtk::Widget>()
        .update_property(&[gtk::accessible::Property::Label(&weekly.at_label)]);
    imp.weekly_share
        .set_visible(at_limit.choice != AtLimit::Nothing);
    imp.weekly_share.set_sensitive(weekly.share_enabled);
    imp.order.set_title(&at_limit.order_label);
    let orders = at_limit.orders.iter();
    listed(
        &imp.order,
        orders.clone().map(|order| order.title.as_str()),
        orders
            .clone()
            .position(|order| order.order == at_limit.order),
    );
    imp.order.set_visible(at_limit.choice != AtLimit::Nothing);
    imp.order.set_sensitive(at_limit.share_enabled);
    in_order(preferences, machine);
    imp.terms.set_title(&at_limit.terms.link_title);
    imp.terms.set_subtitle(&at_limit.terms.sentence);

    let warm = &machine.warm;
    imp.warm_group
        .set_title(&glib::markup_escape_text(&warm.title));
    imp.warm_group
        .set_description(Some(&glib::markup_escape_text(&warm.note)));
    imp.warm_group.set_sensitive(warm.enabled);
    imp.warm_from.set_value(f64::from(warm.from % DAY));
    imp.warm_to.set_value(f64::from(warm.to % DAY));
    imp.none_to_warm
        .set_title(warm.none_enrolled.as_deref().unwrap_or_default());
    imp.none_to_warm.set_visible(warm.none_enrolled.is_some());
    accounts(preferences, machine);
    say(&imp.warm_standing, &[warm.standing.as_deref()]);
}

// `row` lists `titles`, made again only where they change, with the one at `selected` chosen. The
// change it makes is the model's, and sends nothing back: each handler compares with what is shown.
fn listed<'a>(
    row: &adw::ComboRow,
    titles: impl Iterator<Item = &'a str> + Clone,
    selected: Option<usize>,
) {
    let same = row
        .model()
        .and_downcast::<gtk::StringList>()
        .is_some_and(|list| {
            (0..list.n_items())
                .map(|i| list.string(i).unwrap_or_default())
                .eq(titles.clone())
        });
    if !same {
        let titles: Vec<&str> = titles.collect();
        row.set_model(Some(&gtk::StringList::new(&titles)));
    }
    row.set_selected(selected.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32));
}

// A switch for each account, made again only where the accounts listed change.
fn accounts(preferences: &Preferences, machine: &MachineShown) {
    let imp = preferences.imp();
    let accounts = &machine.warm.accounts;
    let listed = imp
        .warm_rows
        .borrow()
        .iter()
        .map(|(qualified, _)| qualified.as_str())
        .eq(accounts.iter().map(|account| account.qualified.as_str()));
    if !listed {
        for (_, row) in imp.warm_rows.take() {
            imp.warm_group.remove(&row);
        }
        let rows = accounts
            .iter()
            .map(|account| {
                let row = adw::SwitchRow::builder().use_markup(false).build();
                let (weak, qualified) = (preferences.downgrade(), account.qualified.clone());
                row.connect_active_notify(move |row| {
                    if let Some(preferences) = weak.upgrade() {
                        warmed(&preferences, &qualified, row.is_active());
                    }
                });
                imp.warm_group.add(&row);
                (account.qualified.clone(), row)
            })
            .collect();
        imp.warm_rows.replace(rows);
    }
    for ((_, row), account) in imp.warm_rows.borrow().iter().zip(accounts) {
        row.set_title(&account.title);
        row.set_subtitle(account.standing.as_deref().unwrap_or_default());
        row.set_active(account.on);
    }
}

// In Your Order's accounts, a row each with the buttons that move it a place, made again only where
// the accounts listed or their order change. Each button is an icon, so its words are its tooltip
// and its name for Orca.
fn in_order(preferences: &Preferences, machine: &MachineShown) {
    let imp = preferences.imp();
    let at_limit = &machine.at_limit;
    let listed: Vec<(&OrderedAccount, &str)> = (at_limit.listed.iter())
        .flat_map(|group| {
            let tool = group.heading.as_deref().unwrap_or_default();
            group.accounts.iter().map(move |account| (account, tool))
        })
        .collect();
    let same = (imp.order_rows.borrow().iter())
        .map(|(qualified, ..)| qualified.as_str())
        .eq(listed.iter().map(|(account, _)| account.qualified.as_str()));
    if !same {
        for (_, row, ..) in imp.order_rows.take() {
            imp.order_group.remove(&row);
        }
        let rows = (listed.iter())
            .map(|(account, _)| {
                let row = adw::ActionRow::builder().use_markup(false).build();
                let button = |icon: &str, up: bool| {
                    let button = gtk::Button::builder()
                        .icon_name(icon)
                        .valign(gtk::Align::Center)
                        .css_classes(["flat"])
                        .build();
                    let (weak, qualified) = (preferences.downgrade(), account.qualified.clone());
                    button.connect_clicked(move |_| {
                        if let Some(preferences) = weak.upgrade() {
                            moved(&preferences, &qualified, up);
                        }
                    });
                    row.add_suffix(&button);
                    button
                };
                let up = button("go-up-symbolic", true);
                let down = button("go-down-symbolic", false);
                imp.order_group.add(&row);
                (account.qualified.clone(), row, up, down)
            })
            .collect();
        imp.order_rows.replace(rows);
    }
    for ((_, row, up, down), (account, tool)) in imp.order_rows.borrow().iter().zip(&listed) {
        row.set_title(&account.title);
        row.set_subtitle(tool);
        for (button, label, intent) in [
            (up, &account.up_label, &account.up),
            (down, &account.down_label, &account.down),
        ] {
            button.set_tooltip_text(Some(label));
            button.update_property(&[gtk::accessible::Property::Label(label)]);
            button.set_sensitive(intent.is_some());
        }
    }
    imp.order_group.set_visible(!listed.is_empty());
    imp.order_group.set_sensitive(at_limit.enabled);
}

// An account moved a place by the person: the order the model made for that move.
fn moved(preferences: &Preferences, qualified: &str, up: bool) {
    let Some(machine) = preferences.machine() else {
        return;
    };
    let account = (machine.at_limit.listed.iter())
        .flat_map(|group| &group.accounts)
        .find(|account| account.qualified == qualified);
    let intent = account.and_then(|account| {
        if up {
            account.up.as_ref()
        } else {
            account.down.as_ref()
        }
    });
    if let Some(intent) = intent {
        preferences.host().send(intent.clone());
    }
}

// What happens at a limit, or its share, chosen by the person.
fn chosen(preferences: &Preferences, share_changed: bool) {
    let Some(machine) = preferences.machine() else {
        return;
    };
    let imp = preferences.imp();
    let at_limit = &machine.at_limit;
    if !at_limit.enabled || (share_changed && !at_limit.share_enabled) {
        return;
    }
    if share_changed {
        preferences.host().send(Intent::SetAtLimitShare {
            at: imp.share.value() as u8,
        });
        return;
    }
    let Some(choice) =
        (at_limit.choices.get(imp.at_limit.selected() as usize)).map(|choice| choice.choice)
    else {
        return;
    };
    preferences.host().send(Intent::SetAtLimitChoice { choice });
}

// Each control sends only the field changed. The actor preserves its current sibling value,
// and deduplicates there: a rapid reversal can equal the snapshot but still be a new edit.
fn weekly_chosen(preferences: &Preferences, share_changed: bool) {
    let Some(machine) = preferences.machine() else {
        return;
    };
    let weekly = &machine.at_limit.weekly;
    if !weekly.enabled || (share_changed && !weekly.share_enabled) {
        return;
    }
    let imp = preferences.imp();
    let intent = if share_changed {
        Intent::SetWeeklyLimitShare {
            at: imp.weekly_share.value() as u8,
        }
    } else {
        Intent::SetWeeklyLimitEnabled {
            on: imp.weekly_limit.is_active(),
        }
    };
    preferences.host().send(intent);
}

// Which account goes first, chosen by the person.
fn ordered(preferences: &Preferences) {
    let Some(machine) = preferences.machine() else {
        return;
    };
    let at_limit = &machine.at_limit;
    let selected = preferences.imp().order.selected() as usize;
    if let Some(order) = (at_limit.orders.get(selected)).map(|order| order.order)
        && order != at_limit.order
    {
        preferences.host().send(Intent::SetOrder { order });
    }
}

fn ranged(preferences: &Preferences) {
    let Some(machine) = preferences.machine() else {
        return;
    };
    let imp = preferences.imp();
    let (from, to) = (imp.warm_from.value() as u16, imp.warm_to.value() as u16);
    let warm = &machine.warm;
    if (from, to) != (warm.from % DAY, warm.to % DAY) {
        preferences.host().send(Intent::SetWarmRange { from, to });
    }
}

fn warmed(preferences: &Preferences, qualified: &str, on: bool) {
    let Some(machine) = preferences.machine() else {
        return;
    };
    let account = (machine.warm.accounts.iter()).find(|account| account.qualified == qualified);
    if let Some(account) = account
        && account.on != on
    {
        preferences.host().send(Intent::SetWarm {
            account: account.account.clone(),
            on,
        });
    }
}
