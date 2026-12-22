//! Settings' Account card in the glass look: who plays now (a big head, the name, how, and the
//! account's skin and cape), and the account card beside it with Microsoft sign-in and the
//! third-party (LittleSkin, Ely.by, Yggdrasil) sign-in form.
//!
//! Not in the mockup, kept in its patterns: the accounts already signed in (Microsoft and
//! third-party, in the account card, with Play as, Skin, Refresh and Sign out), the sign-in's
//! code, progress and problems.

use super::*;
use crate::glass_ui::{self as ui, white, Tone};
use horizon_theme::glass::{ink, radius};

impl Launcher {
    pub(super) fn glass_account(&mut self, cx: &mut Context<Self>) -> Div {
        let wide = self.window_width >= crate::glass_home::WIDE;
        let panel = if self.account_skin.is_some() {
            self.account_skin_panel(cx)
        } else {
            None
        };
        // Signed out, "who plays" would only repeat the account card's call to sign in.
        if self.accounts.selected().is_none() {
            return div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(self.glass_microsoft_card(cx).w_full())
                .children(panel);
        }
        let left = self.glass_who_plays();
        let right = self.glass_microsoft_card(cx);
        let cards = if wide {
            div()
                .flex()
                .flex_row()
                .gap(px(8.))
                .child(left.flex_1().min_w(px(280.)).p(px(20.)))
                .child(right.flex_none().w(px(360.)))
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(left.w_full().min_w_0().p(px(20.)))
                .child(right.w_full())
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(cards)
            .children(panel)
    }

    /// The player now.
    fn glass_who_plays(&mut self) -> Div {
        let t = self.theme;
        let selected = self.accounts.selected().cloned();
        let (key, name, status) = match &selected {
            Some(a) => (
                Some(a.cache_key()),
                a.name.clone(),
                match self.auth_status.get(&a.uuid) {
                    Some(status)
                        if cfg!(target_os = "macos")
                            && status.state == account::session::State::SignInRequired =>
                    {
                        (Tone::Off, tr(status.label()).to_string())
                    }
                    _ => (
                        Tone::Live,
                        format!("{} · {}", a.kind(), tr("online servers too")),
                    ),
                }
            ),
            None => (
                None,
                tr("Sign in").to_string(),
                (Tone::Off, tr(account::NEEDS_OWNER).to_string()),
            ),
        };
        let previews = selected
            .as_ref()
            .map(|a| self.account_skins.previews(a, self.scale));
        let head = div()
            .flex_none()
            .size(px(56.))
            .child(
                self.profile_heads
                    .draw(key.as_deref(), 56., 14., self.scale, &t),
            );
        let header = div().flex().items_center().gap(px(16.)).child(head).child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(10.))
                .child(
                    div()
                        .font_family(horizon_theme::glass::DISPLAY_FONT)
                        .font_weight(FontWeight::SEMIBOLD)
                        // A compact summary: the top bar and the account rows name the
                        // player too, so this is no page headline.
                        .text_size(px(22.))
                        .line_height(px(28.))
                        .text_color(white(ink::FULL))
                        .truncate()
                        .child(name),
                )
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(8.))
                        .child(ui::dot(status.0).mt(px(7.)))
                        .child(
                            ui::text(14., FontWeight::NORMAL, 0.65)
                                .flex_1()
                                .min_w_0()
                                .line_height(px(21.))
                                .child(status.1),
                        ),
                ),
        );
        let mut card = div().flex().flex_col().child(header);
        if let Some((skin, cape)) = previews {
            card = card.child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(8.))
                    .mt(px(18.))
                    .child(skin_preview::preview_frame(&t, 48., 96., skin, "No skin"))
                    .child(skin_preview::preview_frame(&t, 30., 48., cape, "No cape")),
            );
        }
        card
    }

    /// The account card: the accounts signed in here, then signing in with Microsoft or a
    /// third-party service.
    fn glass_microsoft_card(&mut self, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let has_accounts = !self.accounts.accounts.is_empty();
        let any_third_party = self.accounts.accounts.iter().any(|a| !a.is_microsoft());
        let any_microsoft = self.accounts.accounts.iter().any(|a| a.is_microsoft());
        let (rows, _) = if has_accounts {
            ui::flat_rows(|| self.microsoft_rows(cx))
        } else {
            (div(), 0)
        };
        let (title, detail, action) = self.sign_in_parts(cx);
        let configured = account::client_id().is_some();
        let idle = self.sign_in_state.is_none()
            || matches!(self.sign_in_state, Some(SignInState::Done(_)));
        let first = !has_accounts && self.sign_in_target.is_none();
        let heading = if first {
            tr("Play online with your account").to_string()
        } else {
            title
        };
        let note: AnyElement = if first && configured && self.sign_in_state.is_none() {
            div()
                .child(tr(
                    "Sign in with a Microsoft account that owns Minecraft: Java Edition, or a \
                     third-party service account (LittleSkin, Ely.by, or any Yggdrasil service). \
                     Your name, skin and cape come along to online servers.",
                ))
                .into_any_element()
        } else {
            detail.into_any_element()
        };
        // Adding an account is the mockup's white button; signing one in again, the code,
        // the waiting and a needed restart keep their own buttons.
        let adds = idle && self.sign_in_target.is_none() && !self.sign_in_needs_restart();
        let mut actions = div().flex().flex_col().gap(px(8.)).mt(px(20.));
        if adds {
            if configured {
                actions = actions.child(
                    keyboard(
                        div()
                            .id("glass-sign-in")
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(10.))
                            .h(px(48.))
                            .w_full()
                            .rounded(px(radius::ROW))
                            .bg(gpui::white())
                            // On a light plate, Microsoft's white button keeps an edge.
                            .when(ui::light(), |d| d.border_1().border_color(ui::white(0.15)))
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .font_family(horizon_theme::glass::FONT)
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(gpui::rgb(0x100a1f))
                            .child(microsoft::logo(18.))
                            .child(tr("Sign in with Microsoft")),
                        &t,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.start_sign_in();
                        cx.notify();
                    })),
                );
            }
            actions = actions.child(
                keyboard(
                    div()
                        .id("glass-third-party")
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(9.))
                        .h(px(44.))
                        .w_full()
                        .rounded(px(radius::ROW))
                        .bg(white(0.08))
                        .cursor_pointer()
                        .hover(|s| s.bg(white(0.12)))
                        .font_family(horizon_theme::glass::FONT)
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(white(ink::FULL))
                        .child(ui::icon("user", 17., white(ink::FULL)))
                        .child(tr(if self.third_party.open {
                            "Close third-party sign-in"
                        } else {
                            "Sign in with a third-party account"
                        })),
                    &t,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if this.third_party.open {
                        this.third_party.close();
                    } else {
                        this.third_party.open = true;
                        this.third_party.error = None;
                    }
                    cx.notify();
                })),
            );
        } else if let Some(a) = action {
            actions = actions.child(div().child(a));
        }
        if self.third_party.open {
            actions = actions.child(
                div()
                    .mt(px(4.))
                    .p(px(18.))
                    .rounded(px(radius::POPOVER))
                    .bg(white(0.045))
                    .child(self.third_party_form(cx, true)),
            );
        }
        let icon: AnyElement = if any_third_party && !any_microsoft {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(36.))
                .rounded(px(10.))
                .bg(white(0.08))
                .child(ui::icon("user", 20., white(0.85)))
                .into_any_element()
        } else {
            microsoft::logo(36.).into_any_element()
        };
        let footer = if self.third_party.open {
            "The password goes only to the service you enter. Horizon keeps the session token; Java Edition signs in through authlib-injector."
        } else if configured {
            "Microsoft's own page opens in your browser. Horizon never sees your password."
        } else {
            "Third-party sign-in works without a Microsoft account; Java Edition signs in through authlib-injector."
        };
        div()
            .flex()
            .flex_col()
            .rounded(px(16.))
            .bg(white(0.045))
            .p(px(24.))
            .when(has_accounts, |d| {
                d.child(rows.mx(px(-16.)).mt(px(-16.)).mb(px(16.)))
            })
            .child(icon)
            .child(
                div()
                    .mt(px(20.))
                    .font_family(horizon_theme::glass::DISPLAY_FONT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(22.))
                    .line_height(px(27.5))
                    .text_color(white(ink::FULL))
                    .child(heading),
            )
            .child(
                ui::text(14., FontWeight::NORMAL, 0.65)
                    .mt(px(8.))
                    .line_height(px(21.7))
                    .child(note),
            )
            .child(actions)
            .child(
                ui::text(12., FontWeight::NORMAL, 0.45)
                    .mt(px(12.))
                    .line_height(px(18.))
                    .child(tr(footer)),
            )
    }
}
