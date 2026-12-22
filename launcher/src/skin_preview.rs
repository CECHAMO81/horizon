//! Signed-in accounts' skin and cape previews, read from the launcher's `skins/accounts` cache
//! (`horizon_launcher::account_skins`) and baked at the window's scale.
use super::*;
use gpui::RenderImage;
use horizon_launcher::account::Account;
use horizon_launcher::{account_skins, skins};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A baked preview, or None without one.
pub(super) type Preview = Option<Arc<RenderImage>>;

/// Points per skin texel in the preview.
const TEXEL: f32 = 3.;

/// The signed-in account whose read-only skin and cape panel is open in Settings.
#[derive(Default)]
pub(super) struct AccountSkinPanel {
    /// The account's cache key (`account_skins::key`).
    pub(super) key: String,
    /// What the last download did, or why not.
    pub(super) note: Option<Result<String, String>>,
}

#[derive(Default)]
pub(super) struct AccountSkins {
    /// Downloads asked for this run, by account key and the URLs it names.
    requested: HashSet<String>,
    /// Baked skin and cape previews, by account key and scale.
    previews: HashMap<(String, u32), (Preview, Preview)>,
}

impl AccountSkins {
    /// The account's skin front and cape, read from the downloaded pictures.
    pub(super) fn previews(&mut self, account: &Account, scale: f32) -> (Preview, Preview) {
        let key = account_skins::key(account);
        let pixel = (scale * 100.).round() as u32;
        if let Some((skin, cape)) = self.previews.get(&(key.clone(), pixel)) {
            return (skin.clone(), cape.clone());
        }
        let (skin, cape) = account_skins::pictures(&account_skins::dir(), account);
        let model = account_skins::model(account);
        let skin = skin.map(|png| art::bake(&skins::front(&png, model), 16, 32, TEXEL, scale));
        let cape = cape.map(|png| art::bake(&skins::cape_front(&png), 10, 16, TEXEL, scale));
        self.previews
            .insert((key, pixel), (skin.clone(), cape.clone()));
        (skin, cape)
    }

    /// Drops what was baked from an account's pictures after a download.
    pub(super) fn forget(&mut self, key: &str) {
        self.previews.retain(|(k, _), _| k != key);
    }

    /// Whether a download for `request` was already asked for this run.
    fn asked(&mut self, request: &str) -> bool {
        !self.requested.insert(request.to_owned())
    }
}

/// A preview in its frame, or the words for the picture that is missing.
pub(super) fn preview_frame(t: &Theme, w: f32, h: f32, image: Preview, empty: &'static str) -> Div {
    let frame = if t.glass {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(w + 20.))
            .h(px(h + 20.))
            .rounded(px(12.))
            .bg(crate::glass_ui::white(0.04))
    } else {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(w + 24.))
            .h(px(h + 24.))
            .bg(t.well)
    };
    frame.child(match image {
        Some(i) => gpui::img(i).w(px(w)).h(px(h)).into_any_element(),
        None => text(theme::CAPTION)
            .text_color(t.muted)
            .child(tr(empty))
            .into_any_element(),
    })
}

impl Launcher {
    /// Opens or closes the read-only skin and cape panel under the signed-in accounts.
    pub(super) fn open_account_skin(&mut self, key: String) {
        self.account_skin = match self.account_skin.take() {
            Some(p) if p.key == key => None,
            _ => Some(AccountSkinPanel { key, note: None }),
        };
    }

    /// Asks for one account's pictures again, unless this run already did.
    fn fetch_account_skin(&mut self, account: &Account, force: bool) {
        let key = account_skins::key(account);
        let request = format!("{key}|{:?}|{:?}", account.skin, account.cape);
        if force {
            self.account_skins.asked(&request);
        } else if self.account_skins.asked(&request) {
            return;
        }
        let (tx, account) = (self.tx.clone(), account.clone());
        std::thread::spawn(move || {
            let result = account_skins::refresh(&account_skins::dir(), &account);
            let _ = tx.send(Msg::AccountSkin(key, result));
        });
    }

    /// Downloads every signed-in account's skin and cape in the background when their URLs
    /// have not been asked for this run.
    pub(super) fn refresh_account_skins(&mut self) {
        for account in self.accounts.accounts.clone() {
            self.fetch_account_skin(&account, false);
        }
    }

    /// The panel's Refresh: ask the service again, even if this run already did.
    pub(super) fn refresh_account_skin(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(account) = self
            .accounts
            .accounts
            .iter()
            .find(|a| account_skins::key(a) == key)
            .cloned()
        else {
            return;
        };
        self.fetch_account_skin(&account, true);
        if let Some(panel) = &mut self.account_skin {
            if panel.key == key {
                panel.note = None;
            }
        }
        cx.notify();
    }

    /// The signed-in account's skin and cape, read-only: the service manages them, and the game
    /// gets them with the account's session (or through authlib-injector).
    pub(super) fn account_skin_panel(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let t = self.theme;
        let key = self.account_skin.as_ref()?.key.clone();
        let account = match self
            .accounts
            .accounts
            .iter()
            .find(|a| account_skins::key(a) == key)
            .cloned()
        {
            Some(account) => account,
            None => {
                self.account_skin = None;
                return None;
            }
        };
        let (skin, cape) = self.account_skins.previews(&account, self.scale);
        let service = match &account.provider {
            Some(url) => yggdrasil::service_label(url),
            None => "Minecraft".to_string(),
        };
        let note = self.account_skin.as_ref().and_then(|p| p.note.clone());
        let refresh = key.clone();
        Some(
            plate(&t)
                .flex()
                .gap(px(20.))
                .px(px(16.))
                .py(px(14.))
                .mb(px(8.))
                .child(preview_frame(
                    &t,
                    16. * TEXEL,
                    32. * TEXEL,
                    skin,
                    "No skin",
                ))
                .child(preview_frame(
                    &t,
                    10. * TEXEL,
                    16. * TEXEL,
                    cape,
                    "No cape",
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(12.))
                        .child(
                            caps(trf("{name}'s skin", &[("name", &account.name)]))
                                .text_color(t.muted),
                        )
                        .child(text(theme::CAPTION).text_color(t.muted).child(trf(
                            "The skin and cape {service} gives this account; the game gets them when it plays.",
                            &[("service", &service)],
                        )))
                        .child(
                            button("account-skin-refresh", "Refresh", Kind::Secondary, &t)
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.refresh_account_skin(&refresh, cx);
                                })),
                        )
                        .children(note.map(|n| match n {
                            Ok(said) => text(theme::CAPTION)
                                .text_color(t.muted)
                                .child(said),
                            Err(e) => text(theme::CAPTION).text_color(t.danger).child(e),
                        })),
                ),
        )
    }
}
