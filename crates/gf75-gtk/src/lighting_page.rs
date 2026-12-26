// SPDX-License-Identifier: GPL-3.0-or-later

//! Aba da iluminação: liga/desliga, efeito, cor, brilho e velocidade.
//!
//! Os ajustes ficam só na janela até o usuário clicar em "Aplicar".

use std::cell::{Cell, OnceCell, RefCell};
use std::sync::OnceLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gf75_core::{Accent, Change, Draft, Effect, Frame, Lighting, Mode, Rgb, StaticScene, Style};
use gtk::{gio, glib};

use crate::color_section::{ColorChoice, ColorSection};
use crate::details_dialog::reset_hint;
use crate::i18n::tr;
use crate::keyboard_preview::KeyboardPreview;

/// Nomes dos efeitos nativos validados, pelo número. São os do Aula-Hub, do
/// fabricante, e a tradução deles. O 6, que não está lá, usa o do driver online.
const EFFECTS: [(u8, (&str, &str)); 14] = [
    (2, ("Breathing", "Respiração")),
    (3, ("Dream Rainbow", "Arco-íris dos sonhos")),
    (4, ("Instant Trigger", "Disparo instantâneo")),
    (5, ("Rain Walk", "Passeio na chuva")),
    (6, ("Rainbow Wheel", "Roda arco-íris")),
    (7, ("Ripple Spread", "Ondas expansivas")),
    (8, ("Starry Sky", "Céu estrelado")),
    (10, ("Flowing Stream", "Correnteza")),
    (11, ("Drifting", "À deriva")),
    (12, ("Shadow Follow", "Sombra que segue")),
    (13, ("Sine Wave", "Onda senoidal")),
    (15, ("Rotating Windmill", "Moinho giratório")),
    (16, ("Colorful Waterfall", "Cachoeira colorida")),
    (17, ("Flower Bloom", "Flor desabrochando")),
];

/// Quem acompanha uma mudança, registrado depois da criação.
type Listener<T> = RefCell<Option<Box<dyn Fn(T)>>>;

/// Na mesma ordem da lista em `effect_row`.
fn styles() -> &'static [Style] {
    static STYLES: OnceLock<Vec<Style>> = OnceLock::new();
    STYLES.get_or_init(|| {
        let effects = EFFECTS
            .iter()
            .filter_map(|(number, _)| Effect::new(*number).map(Style::Effect));
        std::iter::once(Style::Fixed).chain(effects).collect()
    })
}

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/br/dev/vinicgobbi/gf75/lighting_page.ui")]
    pub struct LightingPage {
        /// Mostra o teclado com os ajustes ainda não aplicados.
        #[template_child]
        pub preview: TemplateChild<KeyboardPreview>,
        /// Como recuperar o teclado, só depois de uma falha de comunicação.
        #[template_child]
        pub reset_group: TemplateChild<adw::PreferencesGroup>,
        /// Diz de onde vem o estado mostrado, ou que ele está sendo lido.
        #[template_child]
        pub keyboard_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub power_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub effect_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub color_section: TemplateChild<ColorSection>,
        #[template_child]
        pub brightness_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub brightness_scale: TemplateChild<gtk::Scale>,
        #[template_child]
        pub speed_row: TemplateChild<adw::ActionRow>,
        /// De 1 a 5, um a mais que no teclado.
        #[template_child]
        pub speed_scale: TemplateChild<gtk::Scale>,
        pub effect_names: gtk::StringList,
        /// Ficam na barra de título e usam as ações abaixo.
        pub apply: gtk::Button,
        pub discard: gtk::Button,
        /// `win.apply` e `win.discard`, que a janela precisa incluir.
        pub apply_action: OnceCell<gio::SimpleAction>,
        pub discard_action: OnceCell<gio::SimpleAction>,
        /// Se a base sem o teclado veio de uma leitura, e não do padrão.
        pub remembered: Cell<bool>,
        pub reading: Cell<bool>,
        /// Estado lido do teclado e ajustes ainda não gravados.
        pub draft: RefCell<Draft>,
        /// Se a cor deve seguir a do sistema. Vale só quando há uma cor em `accent`.
        pub synced: Cell<bool>,
        pub accent: Cell<Accent>,
        /// Ignora os avisos dos controles enquanto o estado é mostrado neles.
        pub updating: Cell<bool>,
        /// Avisa quando o usuário liga ou desliga a cor do sistema.
        pub on_sync: Listener<bool>,
        /// Avisa quando os ajustes pendentes aparecem ou somem.
        pub on_dirty: Listener<bool>,
        /// Avisa o estado mostrado sem a reação ao áudio, para a outra aba.
        pub on_still: Listener<Lighting>,
        /// Avisa quando o usuário descarta os ajustes.
        pub on_discard: Listener<()>,
        /// Recebe os ajustes que o usuário mandou aplicar.
        pub on_apply: Listener<Change>,
        /// Último estado mostrado sem a reação.
        pub still: Cell<Option<Lighting>>,
        /// A reação ao áudio está enviando quadros: nada pode ser aplicado.
        pub reacting: Cell<bool>,
        /// Um pedido foi enviado e o teclado ainda não foi relido.
        pub writing: Cell<bool>,
        /// Último controle em foco, fora os botões de aplicar e descartar.
        pub last_focus: glib::WeakRef<gtk::Widget>,
        /// Os efeitos nativos não foram testados na revisão do teclado conectado.
        pub effects_blocked: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LightingPage {
        const NAME: &'static str = "Gf75LightingPage";
        type Type = super::LightingPage;
        type ParentType = adw::PreferencesPage;

        fn class_init(klass: &mut Self::Class) {
            KeyboardPreview::ensure_type();
            ColorSection::ensure_type();
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for LightingPage {
        fn constructed(&self) {
            self.parent_constructed();
            let page = self.obj();
            self.reset_group.set_description(Some(reset_hint()));
            self.effect_names.append(tr("Static", "Estático"));
            for (_, (english, portuguese)) in EFFECTS {
                self.effect_names.append(tr(english, portuguese));
            }
            self.effect_row.set_model(Some(&self.effect_names));
            page.create_buttons();
            page.connect_controls();
            page.set_accent(Accent::Checking);
        }
    }
    impl WidgetImpl for LightingPage {}
    impl PreferencesPageImpl for LightingPage {}

    #[gtk::template_callbacks]
    impl LightingPage {
        #[template_callback(function)]
        fn format_level(value: f64) -> String {
            format!("{value:.0}")
        }
    }
}

glib::wrapper! {
    pub struct LightingPage(ObjectSubclass<imp::LightingPage>)
        @extends adw::PreferencesPage, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for LightingPage {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl LightingPage {
    fn create_buttons(&self) {
        let imp = self.imp();
        imp.apply.set_label(tr("Apply", "Aplicar"));
        imp.apply.set_tooltip_text(Some(tr(
            "Write the changes to the keyboard",
            "Gravar os ajustes no teclado",
        )));
        imp.apply.add_css_class("suggested-action");
        imp.apply.set_action_name(Some("win.apply"));
        imp.discard.set_label(tr("Discard", "Descartar"));
        imp.discard.set_tooltip_text(Some(tr(
            "Go back to what is on the keyboard",
            "Voltar ao que está no teclado",
        )));
        imp.discard.set_action_name(Some("win.discard"));
        imp.discard.set_visible(false);
    }

    fn connect_controls(&self) {
        let imp = self.imp();
        imp.power_row.connect_active_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |row| {
                let on = row.is_active();
                page.edit(|edits| edits.power = Some(on));
            }
        ));
        imp.effect_row.connect_selected_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |row| {
                // Sem um efeito, foi escolhido o modo desconhecido, que já está em uso.
                let style = styles().get(row.selected() as usize).copied();
                // Os ajustes pendentes eram do efeito anterior. Escolher liga os LEDs.
                page.edit(|edits| {
                    *edits = Change {
                        power: Some(true),
                        style,
                        ..Change::default()
                    };
                });
            }
        ));
        imp.color_section.connect_chosen(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |choice| page.choose(choice)
        ));
        imp.brightness_scale.connect_change_value(glib::clone!(
            #[weak(rename_to = page)]
            self,
            #[upgrade_or]
            glib::Propagation::Stop,
            move |_, _, value| {
                let level = value.round().clamp(1.0, 9.0) as u8;
                page.edit(|edits| edits.brightness = Some(level));
                glib::Propagation::Stop
            }
        ));
        imp.speed_scale.connect_change_value(glib::clone!(
            #[weak(rename_to = page)]
            self,
            #[upgrade_or]
            glib::Propagation::Stop,
            move |_, _, value| {
                let speed = value.round().clamp(1.0, 5.0) as u8 - 1;
                page.edit(|edits| edits.speed = Some(speed));
                glib::Propagation::Stop
            }
        ));

        // Uma ação desativada não é ativada, nem pelo atalho.
        let discard = gio::SimpleAction::new("discard", None);
        discard.set_enabled(false);
        discard.connect_activate(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_, _| {
                page.discard_edits();
                page.restore_focus();
                if let Some(on_discard) = page.imp().on_discard.borrow().as_ref() {
                    on_discard(());
                }
            }
        ));
        let _ = imp.discard_action.set(discard);

        let apply = gio::SimpleAction::new("apply", None);
        apply.set_enabled(false);
        apply.connect_activate(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_, _| {
                // Voltam a responder quando o teclado for relido.
                page.imp().writing.set(true);
                page.apply_action().set_enabled(false);
                page.discard_action().set_enabled(false);
                page.set_sensitive(false);
                if let Some(on_apply) = page.imp().on_apply.borrow().as_ref() {
                    on_apply(page.request());
                }
            }
        ));
        let _ = imp.apply_action.set(apply);

        self.connect_root_notify(|page| {
            let Some(window) = page.root().and_downcast::<gtk::Window>() else {
                return;
            };
            window.connect_focus_widget_notify(glib::clone!(
                #[weak]
                page,
                move |window| {
                    if let Some(focus) = gtk::prelude::GtkWindowExt::focus(window)
                        && !Self::is_button(&focus)
                    {
                        page.imp().last_focus.set(Some(&focus));
                    }
                }
            ));
        });
    }

    /// `win.apply`, que a janela precisa incluir.
    pub fn apply_action(&self) -> &gio::SimpleAction {
        let action = self.imp().apply_action.get();
        action.expect("criada em constructed")
    }

    /// `win.discard`, que a janela precisa incluir.
    pub fn discard_action(&self) -> &gio::SimpleAction {
        let action = self.imp().discard_action.get();
        action.expect("criada em constructed")
    }

    /// Como recuperar o teclado, só depois de uma falha de comunicação.
    pub fn show_reset(&self, visible: bool) {
        self.imp().reset_group.set_visible(visible);
    }

    /// `on_apply` recebe os ajustes que o usuário mandou aplicar.
    pub fn connect_apply(&self, on_apply: impl Fn(Change) + 'static) {
        self.imp().on_apply.replace(Some(Box::new(on_apply)));
    }

    /// Mostra se a cor do sistema está em uso. `on_sync` avisa quando o usuário a
    /// liga ou desliga.
    pub fn connect_sync(&self, synced: bool, on_sync: impl Fn(bool) + 'static) {
        self.set_synced(synced);
        self.imp().on_sync.replace(Some(Box::new(on_sync)));
        self.render();
    }

    /// Se é um dos botões de aplicar e descartar, em cima ou embaixo.
    fn is_button(widget: &gtk::Widget) -> bool {
        widget
            .downcast_ref::<gtk::Button>()
            .and_then(|button| button.action_name())
            .is_some_and(|action| ["win.apply", "win.discard"].contains(&&*action))
    }

    /// Outros dois botões para as mesmas ações, em uma barra que só aparece com
    /// ajustes pendentes.
    pub fn bottom_bar(&self) -> gtk::ActionBar {
        let imp = self.imp();
        let copy = |button: &gtk::Button, class: &[&str]| {
            let copy = gtk::Button::builder().css_classes(class).build();
            for property in ["label", "tooltip-text"] {
                button
                    .bind_property(property, &copy, property)
                    .sync_create()
                    .build();
            }
            copy.set_action_name(button.action_name().as_deref());
            copy
        };
        let bar = gtk::ActionBar::builder().hexpand(true).build();
        bar.pack_start(&copy(&imp.discard, &[]));
        bar.pack_end(&copy(&imp.apply, &["suggested-action"]));
        imp.discard
            .bind_property("visible", &bar, "revealed")
            .sync_create()
            .build();
        bar
    }

    /// Se um pedido foi enviado e o teclado ainda não foi relido.
    pub fn is_writing(&self) -> bool {
        self.imp().writing.get()
    }

    /// Libera os controles depois de uma gravação, que pode ter falhado ou sido
    /// interrompida.
    fn release(&self) {
        let wrote = self.imp().writing.replace(false);
        self.set_sensitive(true);
        self.render();
        if wrote {
            self.restore_focus();
        }
    }

    /// Desativar ou ocultar o controle em foco o deixa sem foco: volta ao último
    /// usado. Se o usuário já foi para outro lugar, não muda nada.
    fn restore_focus(&self) {
        let Some(window) = self.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let usable = |widget: &gtk::Widget| widget.is_mapped() && widget.is_sensitive();
        if gtk::prelude::GtkWindowExt::focus(&window)
            .is_some_and(|focus| usable(&focus) && !Self::is_button(&focus))
        {
            return;
        }
        let restored = self
            .imp()
            .last_focus
            .upgrade()
            .filter(usable)
            .is_some_and(|widget| widget.grab_focus());
        // O controle pode ter sumido, como a cor em um efeito com cores próprias.
        if !restored && self.is_mapped() {
            self.child_focus(gtk::DirectionType::TabForward);
        }
    }

    fn edit(&self, change: impl FnOnce(&mut Change)) {
        let imp = self.imp();
        if !imp.updating.get() {
            imp.draft.borrow_mut().edit(change);
            self.render();
        }
    }

    fn choose(&self, choice: ColorChoice) {
        match choice {
            ColorChoice::System(on) => {
                self.set_synced(on);
                match self.imp().accent.get().color().filter(|_| on) {
                    Some(color) => self.show_color(color),
                    // Sem a cor do sistema, volta a valer a do teclado.
                    None => self.edit(|edits| edits.color = None),
                }
            }
            // Uma cor escolhida à mão deixa de seguir a do sistema.
            ColorChoice::Color(color) => {
                self.set_synced(false);
                self.show_color(color);
            }
            ColorChoice::Multicolor => {
                self.set_synced(false);
                self.edit(|edits| {
                    edits.color = None;
                    edits.multicolor = true;
                    edits.power = Some(true);
                });
            }
        }
    }

    /// Quem escolhe uma cor quer vê-la: liga os LEDs junto.
    fn show_color(&self, color: Rgb) {
        self.edit(|edits| {
            edits.color = Some(color);
            edits.multicolor = false;
            edits.power = Some(true);
        });
    }

    /// Ajustes a enviar, dizendo sempre a que efeito se referem.
    fn request(&self) -> Change {
        self.imp().draft.borrow().pending()
    }

    /// Cor que deve prevalecer sobre a escolhida: a do sistema, se a opção estiver ligada.
    fn follow(&self) -> Option<Rgb> {
        let imp = self.imp();
        imp.accent.get().color().filter(|_| imp.synced.get())
    }

    fn set_synced(&self, on: bool) {
        let imp = self.imp();
        if imp.synced.replace(on) != on
            && let Some(on_sync) = imp.on_sync.borrow().as_ref()
        {
            on_sync(on);
        }
        imp.draft.borrow_mut().set_follow(self.follow());
    }

    /// Se o teclado e a cor do sistema já são conhecidos e nada está sendo gravado.
    pub fn is_ready(&self) -> bool {
        let imp = self.imp();
        imp.draft.borrow().applied().is_some()
            && imp.accent.get() != Accent::Checking
            && self.is_sensitive()
    }

    /// Ajuste que leva a cor do sistema ao teclado, se a opção estiver ligada.
    ///
    /// Com os LEDs desligados ou em um efeito com cores próprias, não há nada a
    /// acompanhar.
    pub fn sync_change(&self) -> Option<Change> {
        self.imp().draft.borrow().follow_change()
    }

    /// Sem uma cor do sistema, a opção fica desativada e explica o motivo. Ela
    /// continua ligada se a preferência estiver salva, porque será retomada.
    pub fn set_accent(&self, accent: Accent) {
        let imp = self.imp();
        imp.accent.set(accent);
        imp.draft.borrow_mut().set_follow(self.follow());
        imp.color_section.set_accent(accent);
        self.render();
    }

    /// Fica com o que está no teclado, sem os ajustes nem a cor do sistema.
    pub fn keep_current(&self) {
        self.set_synced(false);
        self.offer(Change::default());
    }

    /// Recebe o estado lido do teclado, mantendo os ajustes ainda não gravados.
    pub fn update(&self, lighting: &Lighting) {
        let imp = self.imp();
        imp.draft.borrow_mut().set_applied(*lighting);
        imp.remembered.set(true);
        self.release();
    }

    /// Estado a mostrar enquanto o teclado não estiver conectado: o último
    /// lido ou, sem ele, o padrão.
    pub fn set_known(&self, lighting: Option<Lighting>) {
        let imp = self.imp();
        imp.remembered.set(lighting.is_some());
        imp.draft
            .borrow_mut()
            .set_known(lighting.unwrap_or_else(Lighting::fallback));
        self.render();
    }

    /// Oferece ajustes para aplicar, sem gravar. Só valem os que diferem do teclado.
    pub fn offer(&self, change: Change) {
        self.imp().draft.borrow_mut().set_edits(change);
        self.render();
    }

    /// Volta os controles e a prévia ao que está no teclado. Se a cor do sistema
    /// ainda estiver diferente, deixa de segui-la, como ao escolher outra cor.
    pub fn discard_edits(&self) {
        let imp = self.imp();
        let following = {
            let mut draft = imp.draft.borrow_mut();
            draft.discard();
            draft.is_dirty()
        };
        if following {
            self.set_synced(false);
            imp.draft.borrow_mut().discard();
        }
        self.render();
    }

    /// Ajustes ainda não aplicados.
    pub fn edits(&self) -> Change {
        self.imp().draft.borrow().edits()
    }

    pub fn has_edits(&self) -> bool {
        self.imp().draft.borrow().is_dirty()
    }

    /// O cabo foi conectado, e o estado ainda está sendo lido.
    pub fn set_reading(&self, reading: bool) {
        if self.imp().reading.replace(reading) != reading {
            self.render();
        }
    }

    #[cfg(test)]
    pub fn keyboard_subtitle(&self) -> String {
        self.imp()
            .keyboard_row
            .subtitle()
            .unwrap_or_default()
            .into()
    }

    /// Sem o teclado, mostra o último estado lido. Os ajustes continuam, mas só
    /// podem ser aplicados quando ele for conectado pelo cabo.
    pub fn disconnect(&self) {
        self.imp().draft.borrow_mut().disconnect();
        // Uma gravação interrompida não volta a liberar os controles sozinha.
        self.release();
    }

    /// Em uma revisão em que os efeitos não foram testados, só a cor fixa pode ser
    /// escolhida.
    pub fn set_effects_allowed(&self, allowed: bool) {
        let imp = self.imp();
        if imp.effects_blocked.replace(!allowed) == allowed {
            imp.draft.borrow_mut().set_effects_allowed(allowed);
            self.render();
        }
    }

    /// Mostra nos controles o estado lido com os ajustes por cima.
    fn render(&self) {
        let imp = self.imp();
        imp.color_section.show_system(imp.synced.get());
        // Copiado antes de mexer nos controles, que avisam quando mudam.
        let (applied, preview, style, dirty, connected) = {
            let draft = imp.draft.borrow();
            let (Some(applied), Some(preview)) = (draft.base().copied(), draft.preview()) else {
                return;
            };
            (
                applied,
                preview,
                draft.style(),
                draft.is_dirty(),
                draft.is_connected(),
            )
        };
        self.show_still(preview);
        let on = preview.mode != Mode::Off;
        let accepts_color = style.is_none_or(Style::accepts_color);
        let is_effect = matches!(style, Some(Style::Effect(_)));
        // Em um modo desconhecido, sem uma cor escolhida, mostra os da cor fixa.
        let shown = preview.settings(style.unwrap_or(Style::Fixed));
        let color = shown.color.filter(|_| style.is_some());
        let multicolor = is_effect && accepts_color && color.is_none();

        imp.updating.set(true);
        imp.power_row.set_active(on);
        let effects_allowed = !imp.effects_blocked.get();
        imp.power_row.set_subtitle(if on && style.is_none() && !effects_allowed {
            tr(
                "The keyboard is in a mode GF75 does not control. Choosing a color replaces it.",
                "O teclado está em um modo que o GF75 não controla. Escolher uma cor o substitui.",
            )
        } else if on && style.is_none() {
            tr(
                "The keyboard is in a mode GF75 does not control. Choosing an effect or a color replaces it.",
                "O teclado está em um modo que o GF75 não controla. Escolher um efeito ou uma cor o substitui.",
            )
        } else {
            ""
        });
        // O último item só existe com o teclado em um modo desconhecido.
        let unknown = styles().len() as u32;
        let has_unknown = imp.effect_names.n_items() > unknown;
        if applied.mode == Mode::Other && !has_unknown {
            imp.effect_names
                .append(tr("Other Keyboard Mode", "Outro modo do teclado"));
        }
        imp.effect_row.set_selected(
            style
                .and_then(|style| styles().iter().position(|item| *item == style))
                .map_or(unknown, |index| index as u32),
        );
        if applied.mode != Mode::Other && has_unknown {
            imp.effect_names.remove(unknown);
        }
        imp.effect_row.set_sensitive(effects_allowed);
        imp.effect_row.set_subtitle(match style {
            _ if !effects_allowed => tr(
                "Effects not tested on this keyboard's revision",
                "Efeitos não testados na revisão deste teclado",
            ),
            Some(Style::Effect(effect)) if effect.is_reactive() => tr(
                "Lights up only while you type",
                "Só acende enquanto você digita",
            ),
            Some(style) if !style.accepts_color() => {
                tr("Uses its own colors", "Usa as próprias cores")
            }
            _ => "",
        });
        imp.color_section.set_visible(accepts_color);
        imp.color_section.offer_multicolor(is_effect);
        imp.color_section.show_color(color, multicolor);
        if let Some(color) = color {
            imp.color_section.show_custom(color);
        }
        imp.brightness_row.set_sensitive(on && style.is_some());
        imp.speed_row.set_sensitive(on);
        imp.speed_row.set_visible(is_effect);
        imp.brightness_scale.set_value(f64::from(shown.brightness));
        imp.speed_scale.set_value(f64::from(shown.speed) + 1.0);
        let reacting = imp.reacting.get();
        let writing = imp.writing.get();
        self.apply_action()
            .set_enabled(dirty && connected && !reacting && !writing);
        self.discard_action().set_enabled(dirty && !writing);
        imp.apply.set_tooltip_text(Some(if reacting {
            tr(
                "The audio reaction is controlling the LEDs",
                "A reação ao áudio está controlando os LEDs",
            )
        } else if connected {
            tr(
                "Write the changes to the keyboard",
                "Gravar os ajustes no teclado",
            )
        } else {
            tr(
                "Connect the keyboard with the USB cable to apply",
                "Conecte o teclado pelo cabo USB para aplicar",
            )
        }));
        imp.keyboard_row
            .set_subtitle(match (connected, imp.remembered.get()) {
                _ if imp.reading.get() => tr("Reading the keyboard…", "Lendo o teclado…"),
                (true, _) => tr("Connected by USB cable", "Conectado pelo cabo USB"),
                // O motivo aparece no aviso acima da prévia.
                (false, true) => tr(
                    "Showing the last known state",
                    "Mostrando o último estado conhecido",
                ),
                (false, false) => tr("Showing the default state", "Mostrando o estado padrão"),
            });
        self.show_dirty(dirty);
        imp.updating.set(false);
    }

    fn show_dirty(&self, dirty: bool) {
        let imp = self.imp();
        imp.discard.set_visible(dirty);
        if let Some(on_dirty) = imp.on_dirty.borrow().as_ref() {
            on_dirty(dirty);
        }
    }

    /// `on_dirty` recebe se há ajustes não aplicados, a cada mudança.
    pub fn connect_dirty(&self, on_dirty: impl Fn(bool) + 'static) {
        self.imp().on_dirty.replace(Some(Box::new(on_dirty)));
    }

    /// `on_still` recebe o estado mostrado na prévia sem a reação ao áudio.
    pub fn connect_still(&self, on_still: impl Fn(Lighting) + 'static) {
        let imp = self.imp();
        if let Some(lighting) = imp.still.get() {
            on_still(lighting);
        }
        imp.on_still.replace(Some(Box::new(on_still)));
    }

    /// `on_discard` é chamada depois que o usuário descarta os ajustes.
    pub fn connect_discard(&self, on_discard: impl Fn() + 'static) {
        self.imp()
            .on_discard
            .replace(Some(Box::new(move |()| on_discard())));
    }

    fn show_still(&self, lighting: Lighting) {
        let imp = self.imp();
        imp.still.set(Some(lighting));
        if !imp.reacting.get() {
            imp.preview.set_scene(StaticScene::new(lighting));
        }
        if let Some(on_still) = imp.on_still.borrow().as_ref() {
            on_still(lighting);
        }
    }

    /// Quadro da reação ao áudio no teclado agora, ou `None` quando ela parou.
    /// Enquanto ela envia, a prévia mostra o quadro e nada pode ser aplicado.
    pub fn show_live(&self, frame: Option<Frame>) {
        let imp = self.imp();
        let reacting = frame.is_some();
        let changed = imp.reacting.replace(reacting) != reacting;
        match frame {
            Some(frame) => imp.preview.show_live(frame),
            None => {
                if let Some(lighting) = imp.still.get() {
                    imp.preview.set_scene(StaticScene::new(lighting));
                }
            }
        }
        if changed {
            self.render();
        }
    }

    #[cfg(test)]
    pub fn is_reacting(&self) -> bool {
        self.imp().reacting.get()
    }
}

#[cfg(test)]
pub mod tests {
    use std::rc::Rc;

    use gf75_core::{Layout, Settings};

    use super::*;
    use crate::color_section::{PRESETS, to_rgba};

    impl LightingPage {
        /// Iluminação mostrada na prévia, com os ajustes.
        pub fn preview_lighting(&self) -> Option<Lighting> {
            self.imp().draft.borrow().preview()
        }
    }

    /// Desconecta e descarta, para começar cada caso do zero.
    fn forget(controls: &LightingPage) {
        controls.disconnect();
        controls.imp().draft.borrow_mut().discard();
    }

    /// As situações em que o ambiente não fornece a cor de destaque.
    const MISSING: [Accent; 4] = [
        Accent::Checking,
        Accent::NoPortal,
        Accent::Unsupported,
        Accent::Unset,
    ];

    /// Chamado pelo teste com sessão gráfica, em `window`.
    pub fn check_controls() {
        let sent = Rc::new(Cell::new(Vec::new()));
        let record = sent.clone();
        let synced = Rc::new(Cell::new(None));
        let record_sync = synced.clone();
        let controls = LightingPage::default();
        controls.connect_sync(false, move |on| record_sync.set(Some(on)));
        controls.connect_apply(move |change| {
            let mut changes: Vec<Change> = record.take();
            changes.push(change);
            record.set(changes);
        });
        let blue = Rgb::new(0x35, 0x84, 0xe4);
        let lighting = |mode, color, brightness| Lighting {
            mode,
            color,
            brightness,
            custom_slot: PRESETS[0].1,
            effects: Default::default(),
        };
        let move_to = |value: f64| {
            let _: bool = controls
                .imp()
                .brightness_scale
                .emit_by_name("change-value", &[&gtk::ScrollType::Jump, &value]);
        };

        // Mostrar o estado não cria ajustes.
        for state in [
            lighting(Mode::Fixed, Some(blue), 9),
            lighting(Mode::Off, Some(blue), 3),
            lighting(Mode::Other, None, 0),
            lighting(Mode::Fixed, Some(PRESETS[2].1), 9),
        ] {
            controls.update(&state);
            assert!(controls.imp().draft.borrow().edits().is_empty());
            assert!(!controls.apply_action().is_enabled());
        }
        assert!(controls.imp().color_section.preset(2).is_active());

        // Nada é enviado antes de "Aplicar", e tudo vai em um só pedido.
        controls.imp().color_section.preset(5).emit_clicked();
        controls
            .imp()
            .color_section
            .custom_button()
            .set_rgba(&to_rgba(blue));
        for value in [8.2, 6.0, 3.6] {
            move_to(value);
        }
        // Reler o teclado não desfaz os ajustes.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        assert_eq!(controls.imp().brightness_scale.value(), 4.0);
        assert_eq!(sent.take(), []);
        controls.apply_action().activate(None);
        let expected = Change {
            style: Some(Style::Fixed),
            color: Some(blue),
            brightness: Some(4),
            ..Change::default()
        };
        assert_eq!(sent.take(), [expected]);
        assert!(!controls.apply_action().is_enabled() && !controls.is_sensitive());

        // Se falhar, os ajustes continuam prontos para tentar de novo.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        assert_eq!(controls.request(), expected);
        assert!(controls.apply_action().is_enabled() && controls.is_sensitive());

        controls.update(&lighting(Mode::Fixed, Some(blue), 4));
        assert!(controls.imp().draft.borrow().edits().is_empty());
        assert!(!controls.apply_action().is_enabled());

        // Voltar ao valor do teclado também limpa o ajuste.
        controls.imp().power_row.set_active(false);
        assert!(controls.apply_action().is_enabled());
        controls.imp().power_row.set_active(true);
        assert!(!controls.apply_action().is_enabled());

        // Com os LEDs apagados ou em outro efeito, escolher a cor os liga.
        controls.update(&lighting(Mode::Off, Some(blue), 4));
        controls.imp().color_section.preset(0).emit_clicked();
        assert!(controls.imp().power_row.is_active());
        assert_eq!(controls.imp().draft.borrow().edits().power, Some(true));
        // Desligar de novo mantém a cor escolhida, mas não liga os LEDs.
        controls.imp().power_row.set_active(false);
        assert_eq!(controls.imp().draft.borrow().edits().power, Some(false));
        assert_eq!(
            controls.imp().draft.borrow().edits().color,
            Some(PRESETS[0].1)
        );
        forget(&controls);
        controls.update(&lighting(Mode::Other, Some(PRESETS[0].1), 4));
        assert!(!controls.imp().color_section.preset(0).is_active());
        assert!(!controls.imp().brightness_row.is_sensitive());
        controls.imp().color_section.preset(0).emit_clicked();
        assert_eq!(
            controls.imp().draft.borrow().edits().color,
            Some(PRESETS[0].1)
        );
        assert!(controls.imp().brightness_row.is_sensitive());

        // Desconectar mantém os ajustes, mas não deixa aplicar.
        controls.imp().color_section.preset(0).emit_clicked();
        controls.disconnect();
        assert!(controls.has_edits() && !controls.apply_action().is_enabled());
        assert!(controls.imp().discard.is_visible() && controls.is_sensitive());
        assert!(
            controls.imp().color_section.preset(0).is_active(),
            "a prévia continua com o ajuste"
        );
        controls.update(&lighting(Mode::Fixed, Some(blue), 4));
        assert!(controls.apply_action().is_enabled());
        forget(&controls);
        controls.update(&lighting(Mode::Fixed, Some(blue), 4));
        assert!(controls.imp().draft.borrow().edits().is_empty());

        // A última escolha só é oferecida no que difere do teclado.
        let choice = Change {
            color: Some(blue),
            brightness: Some(7),
            ..Change::default()
        };
        controls.offer(choice);
        assert!(controls.apply_action().is_enabled());
        assert_eq!(controls.imp().draft.borrow().edits().color, None);
        assert_eq!(controls.imp().brightness_scale.value(), 7.0);
        controls.offer(Change::default());
        assert!(!controls.has_edits());
        controls.update(&lighting(Mode::Off, None, 7));
        controls.offer(choice);
        assert_eq!(
            controls.imp().draft.borrow().edits().power,
            Some(false),
            "não liga os LEDs"
        );
        forget(&controls);

        // Sem cor do sistema, a opção não pode ser usada e o resto funciona.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        let mut reasons = Vec::new();
        for accent in MISSING {
            controls.set_accent(accent);
            assert!(
                !controls.imp().color_section.system_row().is_sensitive()
                    && !controls.imp().color_section.system_row().is_active()
            );
            reasons.push(
                controls
                    .imp()
                    .color_section
                    .system_row()
                    .subtitle()
                    .unwrap(),
            );
            assert!(!controls.has_edits() && controls.is_sensitive());
            controls.imp().color_section.preset(5).emit_clicked();
            move_to(3.0);
            assert_eq!(controls.edits().color, Some(PRESETS[5].1));
            assert_eq!(controls.edits().brightness, Some(3));
            assert_eq!(synced.take(), None);
            controls.discard_edits();
        }
        reasons.sort();
        reasons.dedup();
        assert_eq!(
            reasons.len(),
            MISSING.len(),
            "cada situação tem o seu motivo"
        );

        // Ligar a opção oferece a cor do sistema; escolher outra a desliga.
        controls.set_accent(Accent::Available(blue));
        assert!(controls.imp().color_section.system_row().is_sensitive() && !controls.has_edits());
        controls.imp().color_section.system_row().set_active(true);
        assert_eq!(synced.take(), Some(true));
        assert_eq!(controls.imp().draft.borrow().edits().color, Some(blue));
        controls.imp().color_section.preset(5).emit_clicked();
        assert_eq!(synced.take(), Some(false));
        assert!(!controls.imp().color_section.system_row().is_active());
        assert_eq!(
            controls.imp().draft.borrow().edits().color,
            Some(PRESETS[5].1)
        );

        // Desligar a opção volta à cor do teclado.
        controls.imp().color_section.system_row().set_active(true);
        controls.imp().color_section.system_row().set_active(false);
        assert_eq!(synced.take(), Some(false));
        assert!(!controls.has_edits());

        // Perder o portal não apaga a preferência.
        controls.imp().color_section.system_row().set_active(true);
        synced.take();
        forget(&controls);
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        for accent in MISSING {
            controls.set_accent(accent);
            assert!(
                controls.imp().color_section.system_row().is_active()
                    && !controls.imp().color_section.system_row().is_sensitive()
            );
            assert!(!controls.has_edits(), "sem a cor, nada a aplicar");
            assert_eq!(controls.sync_change(), None);
            controls.set_accent(Accent::Available(blue));
            assert!(
                controls.imp().color_section.system_row().is_active()
                    && controls.imp().color_section.system_row().is_sensitive()
            );
            assert_eq!(synced.take(), None);
        }

        // Escolher outra cor deixa de seguir a do sistema, mesmo sem ela.
        controls.set_accent(Accent::Unsupported);
        controls.imp().color_section.preset(5).emit_clicked();
        assert!(!controls.imp().color_section.system_row().is_active());
        assert_eq!(synced.take(), Some(false));
        controls.set_accent(Accent::Available(blue));
        assert!(!controls.imp().color_section.system_row().is_active());
        assert_eq!(controls.edits().color, Some(PRESETS[5].1));
        controls.discard_edits();
        controls.imp().color_section.system_row().set_active(true);
        synced.take();

        // Só acompanha uma cor fixa acesa e diferente.
        let follow = Some(Change {
            style: Some(Style::Fixed),
            color: Some(blue),
            ..Change::default()
        });
        for (mode, color, expected) in [
            (Mode::Fixed, Some(PRESETS[2].1), follow),
            (Mode::Fixed, None, follow),
            (Mode::Fixed, Some(blue), None),
            (Mode::Off, Some(PRESETS[2].1), None),
            (Mode::Other, Some(PRESETS[2].1), None),
        ] {
            controls.update(&lighting(mode, color, 9));
            assert_eq!(controls.sync_change(), expected, "{mode:?} {color:?}");
        }

        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        controls.keep_current();
        assert_eq!(synced.take(), Some(false));
        assert!(!controls.has_edits());
        assert_eq!(controls.sync_change(), None);
        assert_eq!(sent.take(), []);

        // Descartar volta ao que está no teclado, e o aviso some.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        let dirty = Rc::new(Cell::new(None));
        let record = dirty.clone();
        controls.connect_dirty(move |on| record.set(Some(on)));
        assert!(!controls.imp().discard.is_visible());
        controls.imp().color_section.preset(5).emit_clicked();
        move_to(3.0);
        assert!(controls.imp().discard.is_visible() && controls.apply_action().is_enabled());
        assert_eq!(dirty.take(), Some(true));

        // Com a reação ao áudio enviando quadros, nada pode ser aplicado.
        let live = Frame::off(&Layout::f75(), gf75_core::Accuracy::Exact);
        controls.show_live(Some(live.clone()));
        assert!(controls.is_reacting());
        assert!(!controls.apply_action().is_enabled());
        assert_eq!(controls.imp().preview.current_frame(), Some(live));
        controls.show_live(None);
        assert!(controls.apply_action().is_enabled());
        assert_ne!(
            controls.imp().preview.current_frame(),
            Some(Frame::off(&Layout::f75(), gf75_core::Accuracy::Exact))
        );

        controls.discard_action().activate(None);
        assert!(!controls.has_edits());
        assert!(!controls.imp().discard.is_visible() && !controls.apply_action().is_enabled());
        assert_eq!(dirty.take(), Some(false));
        assert!(controls.imp().color_section.preset(2).is_active());
        assert_eq!(controls.imp().brightness_scale.value(), 9.0);

        // Com a cor do sistema diferente, descartar deixa de segui-la.
        controls.imp().color_section.system_row().set_active(true);
        assert_eq!(synced.take(), Some(true));
        assert!(controls.has_edits());
        controls.discard_action().activate(None);
        assert!(!controls.has_edits() && !controls.imp().color_section.system_row().is_active());
        assert_eq!(synced.take(), Some(false));

        // Durante a gravação, não dá para descartar.
        controls.imp().color_section.preset(5).emit_clicked();
        controls.apply_action().activate(None);
        assert!(!controls.discard_action().is_enabled());
        assert_eq!(sent.take().len(), 1);
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[5].1), 9));
        assert!(!controls.discard_action().is_enabled() && !controls.imp().discard.is_visible());

        // Sem o teclado, a origem do estado mostrado aparece na primeira linha.
        let connected = controls.imp().keyboard_row.subtitle().unwrap();
        controls.disconnect();
        assert_ne!(controls.imp().keyboard_row.subtitle().unwrap(), connected);
        let remembered = controls.imp().keyboard_row.subtitle().unwrap();
        controls.set_known(None);
        assert_ne!(controls.imp().keyboard_row.subtitle().unwrap(), remembered);
        // Uma gravação interrompida pela desconexão libera os controles.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[5].1), 9));
        controls.imp().color_section.preset(0).emit_clicked();
        controls.apply_action().activate(None);
        assert_eq!(sent.take().len(), 1);
        controls.disconnect();
        assert!(controls.is_sensitive() && controls.discard_action().is_enabled());
        forget(&controls);
        check_effects(&controls, &sent);
    }

    fn check_effects(controls: &LightingPage, sent: &Cell<Vec<Change>>) {
        let (blue, red) = (Rgb::new(0x35, 0x84, 0xe4), PRESETS[0].1);
        let effect = |number| Effect::new(number).unwrap();
        let style = |number| Some(Style::Effect(effect(number)));
        let state = |mode, color| Lighting {
            mode,
            color: Some(red),
            brightness: 9,
            custom_slot: red,
            effects: [Settings {
                color,
                brightness: 7,
                speed: 3,
            }; 17],
        };
        let pick = |wanted: Option<Style>| {
            let index = styles().iter().position(|s| Some(*s) == wanted);
            controls
                .imp()
                .effect_row
                .set_selected(index.unwrap() as u32);
        };
        let reset = |state| {
            forget(controls);
            controls.update(&state);
            assert!(!controls.has_edits());
        };

        // Todos os validados têm nome, na mesma ordem.
        let validated: Vec<Style> = Effect::all()
            .filter(|effect| effect.is_validated())
            .map(Style::Effect)
            .collect();
        assert_eq!(styles()[1..], validated);

        // Escolher um efeito mostra os ajustes dele e descarta os do anterior.
        reset(state(Mode::Fixed, None));
        assert!(
            !controls.imp().speed_row.is_visible()
                && !controls.imp().color_section.offers_multicolor()
        );
        controls.imp().color_section.preset(5).emit_clicked();
        pick(style(6));
        assert_eq!(controls.imp().brightness_scale.value(), 7.0);
        assert_eq!(controls.imp().speed_scale.value(), 4.0);
        assert!(
            controls.imp().speed_row.is_visible()
                && controls.imp().color_section.multicolor_button().is_active()
        );
        let _: bool = controls
            .imp()
            .speed_scale
            .emit_by_name("change-value", &[&gtk::ScrollType::Jump, &1.0]);
        controls.apply_action().activate(None);
        let swirl = Change {
            style: style(6),
            speed: Some(0),
            ..Change::default()
        };
        assert_eq!(sent.take(), [swirl]);
        controls.update(&state(Mode::Fixed, None));
        assert_eq!(controls.request(), swirl, "a falha mantém os ajustes");

        // Cor e multicolorido se excluem.
        reset(state(Mode::Effect(effect(6)), Some(red)));
        assert!(controls.imp().color_section.preset(0).is_active());
        controls
            .imp()
            .color_section
            .multicolor_button()
            .emit_clicked();
        assert!(
            controls.request().multicolor
                && controls.imp().color_section.multicolor_button().is_active()
        );
        controls.imp().color_section.preset(3).emit_clicked();
        assert!(!controls.request().multicolor);
        assert_eq!(controls.request().color, Some(PRESETS[3].1));
        controls.imp().color_section.preset(0).emit_clicked();
        assert!(!controls.has_edits());

        // Voltar ao efeito aceso ou à cor fixa.
        pick(style(3));
        pick(style(6));
        assert!(!controls.has_edits());
        pick(Some(Style::Fixed));
        assert_eq!(controls.request().style, Some(Style::Fixed));

        // Desligado, lembra o efeito; ligar de novo o seleciona.
        reset(state(Mode::Effect(effect(6)), Some(red)));
        controls.imp().power_row.set_active(false);
        let off = Change {
            power: Some(false),
            ..Change::default()
        };
        assert_eq!(controls.request(), off);
        controls.update(&state(Mode::Off, Some(red)));
        assert!(!controls.has_edits());
        assert_eq!(controls.imp().draft.borrow().style(), style(6));
        controls.imp().power_row.set_active(true);
        let on = Change {
            power: Some(true),
            style: style(6),
            ..Change::default()
        };
        assert_eq!(controls.request(), on);
        controls.imp().power_row.set_active(false);
        assert!(!controls.has_edits());
        pick(Some(Style::Fixed));
        assert_eq!(controls.request().style, Some(Style::Fixed));
        assert_eq!(controls.request().power, Some(true));

        // A cor do sistema também vale para os efeitos que aceitam cor.
        controls.set_accent(Accent::Available(blue));
        reset(state(Mode::Effect(effect(6)), Some(red)));
        controls.imp().color_section.system_row().set_active(true);
        let follow = Change {
            style: style(6),
            color: Some(blue),
            ..Change::default()
        };
        assert_eq!(controls.request(), follow);
        assert_eq!(controls.sync_change(), Some(follow));
        controls
            .imp()
            .color_section
            .multicolor_button()
            .emit_clicked();
        assert!(!controls.imp().synced.get());

        // Nos que têm cores próprias, a cor some e a preferência continua.
        controls.imp().color_section.system_row().set_active(true);
        for number in [3, 15, 16, 17] {
            forget(controls);
            controls.update(&state(Mode::Effect(effect(number)), None));
            assert!(!controls.has_edits() && !controls.imp().color_section.is_visible());
            assert_eq!(controls.sync_change(), None);
            assert!(controls.imp().synced.get());
        }
        controls.set_synced(false);

        // Um modo desconhecido tem um item próprio, que some depois.
        reset(state(Mode::Other, None));
        let unknown = styles().len() as u32;
        assert_eq!(controls.imp().effect_row.selected(), unknown);
        pick(Some(Style::Fixed));
        assert_eq!(controls.request().style, Some(Style::Fixed));
        controls.imp().effect_row.set_selected(unknown);
        assert!(!controls.has_edits());
        reset(state(Mode::Fixed, None));
        assert_eq!(controls.imp().effect_names.n_items(), unknown);
        assert_eq!(controls.imp().effect_row.selected(), 0);

        // Em uma revisão não testada, os efeitos ficam desativados, com o motivo,
        // e a prévia e a cor continuam funcionando.
        pick(style(6));
        controls.set_effects_allowed(false);
        assert!(!controls.has_edits() && !controls.imp().effect_row.is_sensitive());
        assert!(!controls.imp().effect_row.subtitle().unwrap().is_empty());
        controls.update(&state(Mode::Other, None));
        controls.imp().color_section.preset(3).emit_clicked();
        assert_eq!(controls.request().style, Some(Style::Fixed));
        assert_eq!(controls.preview_lighting().unwrap().mode, Mode::Fixed);
        assert!(controls.apply_action().is_enabled());
        reset(state(Mode::Fixed, None));
        controls.set_effects_allowed(true);
        assert!(controls.imp().effect_row.is_sensitive());
        assert_eq!(controls.imp().effect_row.subtitle().as_deref(), Some(""));
        assert_eq!(sent.take(), []);
    }
}
