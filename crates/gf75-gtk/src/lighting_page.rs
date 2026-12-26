// SPDX-License-Identifier: GPL-3.0-or-later

//! Aba da iluminação: liga/desliga, efeito, cor, brilho e velocidade.
//!
//! Os ajustes ficam só na janela até o usuário clicar em "Aplicar".

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gf75_core::{
    Accent, Change, Draft, Effect, Frame, Layout, Lighting, Mode, Rgb, StaticScene, Style,
};
use gtk::{gio, glib};

use crate::color_section::{ColorGrid, accent_description, color_button, from_rgba, to_rgba};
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

pub struct LightingPage {
    pub page: adw::PreferencesPage,
    /// Ficam na barra de título e usam as ações abaixo.
    pub apply: gtk::Button,
    pub discard: gtk::Button,
    /// `win.apply` e `win.discard`, que a janela precisa incluir.
    pub apply_action: gio::SimpleAction,
    pub discard_action: gio::SimpleAction,
    /// Mostra o teclado com os ajustes ainda não aplicados.
    preview: KeyboardPreview,
    /// Como recuperar o teclado, só depois de uma falha de comunicação.
    pub reset: adw::PreferencesGroup,
    /// Diz de onde vem o estado mostrado, ou que ele está sendo lido.
    keyboard_row: adw::ActionRow,
    /// Se a base sem o teclado veio de uma leitura, e não do padrão.
    remembered: Cell<bool>,
    reading: Cell<bool>,
    power: adw::SwitchRow,
    effect: adw::ComboRow,
    effect_names: gtk::StringList,
    /// Na mesma ordem da lista em `effect`.
    styles: Vec<Style>,
    colors: adw::PreferencesGroup,
    sync: adw::SwitchRow,
    grid: gtk::FlowBox,
    presets: Vec<(gtk::ToggleButton, Rgb)>,
    multicolor: gtk::ToggleButton,
    multicolor_cell: gtk::FlowBoxChild,
    custom: gtk::ColorDialogButton,
    brightness_row: adw::ActionRow,
    brightness: gtk::Scale,
    speed_row: adw::ActionRow,
    /// De 1 a 5, um a mais que no teclado.
    speed: gtk::Scale,
    /// Estado lido do teclado e ajustes ainda não gravados.
    draft: RefCell<Draft>,
    /// Se a cor deve seguir a do sistema. Vale só quando há uma cor em `accent`.
    synced: Cell<bool>,
    accent: Cell<Accent>,
    /// Ignora os avisos dos controles enquanto o estado é mostrado neles.
    updating: Cell<bool>,
    on_sync: Box<dyn Fn(bool)>,
    /// Avisa quando os ajustes pendentes aparecem ou somem.
    on_dirty: Listener<bool>,
    /// Avisa o estado mostrado sem a reação ao áudio, para a outra aba.
    on_still: Listener<Lighting>,
    /// Avisa quando o usuário descarta os ajustes.
    on_discard: Listener<()>,
    /// Último estado mostrado sem a reação.
    still: Cell<Option<Lighting>>,
    /// A reação ao áudio está enviando quadros: nada pode ser aplicado.
    reacting: Cell<bool>,
    /// Um pedido foi enviado e o teclado ainda não foi relido.
    writing: Cell<bool>,
    /// Último controle em foco, fora os botões de aplicar e descartar.
    last_focus: glib::WeakRef<gtk::Widget>,
    /// Os efeitos nativos foram testados na revisão do teclado conectado.
    effects_allowed: Cell<bool>,
}

impl LightingPage {
    /// `on_sync` avisa quando o usuário liga ou desliga a cor do sistema.
    pub fn new(
        synced: bool,
        on_sync: impl Fn(bool) + 'static,
        on_apply: impl Fn(Change) + 'static,
    ) -> Rc<Self> {
        let power = adw::SwitchRow::builder()
            .title(tr("Lighting", "Iluminação"))
            .build();

        let styles: Vec<Style> = std::iter::once(Style::Fixed)
            .chain(
                EFFECTS
                    .iter()
                    .filter_map(|(number, _)| Effect::new(*number).map(Style::Effect)),
            )
            .collect();
        let names: Vec<&str> = std::iter::once(tr("Static", "Estático"))
            .chain(
                EFFECTS
                    .iter()
                    .map(|(_, (english, portuguese))| tr(english, portuguese)),
            )
            .collect();
        let effect_names = gtk::StringList::new(&names);
        let effect = adw::ComboRow::builder()
            .title(tr("Effect", "Efeito"))
            .model(&effect_names)
            .build();

        let sync = adw::SwitchRow::builder()
            .title(tr("Use System Color", "Usar cor do sistema"))
            .build();

        let ColorGrid {
            grid,
            presets,
            multicolor,
            multicolor_cell,
        } = ColorGrid::new();

        let custom = color_button();
        let custom_row = adw::ActionRow::builder()
            .title(tr("Other Color", "Outra cor"))
            .activatable_widget(&custom)
            // O foco fica no botão, sem uma segunda parada na linha.
            .focusable(false)
            .build();
        custom_row.add_suffix(&custom);

        let (brightness_row, brightness) = scale_row(tr("Brightness", "Brilho"), 9.0);
        let (speed_row, speed) = scale_row(
            tr("Speed", "Velocidade"),
            f64::from(Effect::MAX_SPEED) + 1.0,
        );

        let keyboard = adw::PreferencesGroup::new();
        let keyboard_row = adw::ActionRow::builder().title("Aula F75").build();
        keyboard.add(&keyboard_row);
        keyboard.add(&power);
        keyboard.add(&effect);
        let colors = adw::PreferencesGroup::builder()
            .title(tr("Color", "Cor"))
            .build();
        let grid_row = adw::PreferencesRow::builder()
            .child(&grid)
            .activatable(false)
            .focusable(false)
            .build();
        colors.add(&sync);
        colors.add(&grid_row);
        colors.add(&custom_row);
        let level = adw::PreferencesGroup::new();
        level.add(&brightness_row);
        level.add(&speed_row);

        let preview = KeyboardPreview::new(Layout::f75());
        let shown = adw::PreferencesGroup::new();
        shown.add(&preview);

        let reset = adw::PreferencesGroup::builder()
            .description(reset_hint())
            .visible(false)
            .build();

        let page = adw::PreferencesPage::new();
        page.add(&shown);
        page.add(&reset);
        page.add(&keyboard);
        page.add(&colors);
        page.add(&level);

        let apply = gtk::Button::builder()
            .label(tr("Apply", "Aplicar"))
            .tooltip_text(tr(
                "Write the changes to the keyboard",
                "Gravar os ajustes no teclado",
            ))
            .css_classes(["suggested-action"])
            .action_name("win.apply")
            .build();

        let discard = gtk::Button::builder()
            .label(tr("Discard", "Descartar"))
            .tooltip_text(tr(
                "Go back to what is on the keyboard",
                "Voltar ao que está no teclado",
            ))
            .action_name("win.discard")
            .visible(false)
            .build();

        let apply_action = gio::SimpleAction::new("apply", None);
        apply_action.set_enabled(false);
        let discard_action = gio::SimpleAction::new("discard", None);
        discard_action.set_enabled(false);

        let controls = Rc::new(Self {
            page,
            apply,
            discard,
            apply_action,
            discard_action,
            preview,
            reset,
            keyboard_row,
            remembered: Cell::default(),
            reading: Cell::default(),
            power,
            effect,
            effect_names,
            styles,
            colors,
            sync,
            grid,
            presets,
            multicolor,
            multicolor_cell,
            custom,
            brightness_row,
            brightness,
            speed_row,
            speed,
            draft: RefCell::default(),
            synced: Cell::new(synced),
            accent: Cell::default(),
            updating: Cell::default(),
            on_sync: Box::new(on_sync),
            on_dirty: RefCell::default(),
            on_still: RefCell::default(),
            on_discard: RefCell::default(),
            still: Cell::default(),
            reacting: Cell::default(),
            writing: Cell::default(),
            last_focus: glib::WeakRef::new(),
            effects_allowed: Cell::new(true),
        });
        controls.connect(on_apply);
        controls.set_accent(Accent::Checking);
        controls
    }

    fn connect(self: &Rc<Self>, on_apply: impl Fn(Change) + 'static) {
        let weak = Rc::downgrade(self);
        self.power.connect_active_notify(move |row| {
            if let Some(controls) = weak.upgrade() {
                let on = row.is_active();
                controls.edit(|edits| edits.power = Some(on));
            }
        });

        let weak = Rc::downgrade(self);
        self.effect.connect_selected_notify(move |row| {
            if let Some(controls) = weak.upgrade() {
                // Sem um efeito, foi escolhido o modo desconhecido, que já está em uso.
                let style = controls.styles.get(row.selected() as usize).copied();
                // Os ajustes pendentes eram do efeito anterior. Escolher liga os LEDs.
                controls.edit(|edits| {
                    *edits = Change {
                        power: Some(true),
                        style,
                        ..Change::default()
                    };
                });
            }
        });

        let weak = Rc::downgrade(self);
        self.sync.connect_active_notify(move |row| {
            if let Some(controls) = weak.upgrade()
                && !controls.updating.get()
            {
                let on = row.is_active();
                controls.set_synced(on);
                match controls.accent.get().color().filter(|_| on) {
                    Some(color) => controls.show_color(color),
                    // Sem a cor do sistema, volta a valer a do teclado.
                    None => controls.edit(|edits| edits.color = None),
                }
            }
        });

        for (button, color) in &self.presets {
            let (weak, color) = (Rc::downgrade(self), *color);
            button.connect_clicked(move |_| {
                if let Some(controls) = weak.upgrade() {
                    controls.edit_color(color);
                }
            });
        }

        let weak = Rc::downgrade(self);
        self.multicolor.connect_clicked(move |_| {
            if let Some(controls) = weak.upgrade()
                && !controls.updating.get()
            {
                controls.set_synced(false);
                controls.edit(|edits| {
                    edits.color = None;
                    edits.multicolor = true;
                    edits.power = Some(true);
                });
            }
        });

        // Só muda quando o usuário confirma a cor na janela de escolha.
        let weak = Rc::downgrade(self);
        self.custom.connect_rgba_notify(move |button| {
            if let Some(controls) = weak.upgrade() {
                controls.edit_color(from_rgba(&button.rgba()));
            }
        });

        let weak = Rc::downgrade(self);
        self.brightness.connect_change_value(move |_, _, value| {
            if let Some(controls) = weak.upgrade() {
                let level = value.round().clamp(1.0, 9.0) as u8;
                controls.edit(|edits| edits.brightness = Some(level));
            }
            glib::Propagation::Stop
        });

        let weak = Rc::downgrade(self);
        self.speed.connect_change_value(move |_, _, value| {
            if let Some(controls) = weak.upgrade() {
                let speed = value.round().clamp(1.0, 5.0) as u8 - 1;
                controls.edit(|edits| edits.speed = Some(speed));
            }
            glib::Propagation::Stop
        });

        // Uma ação desativada não é ativada, nem pelo atalho.
        let weak = Rc::downgrade(self);
        self.discard_action.connect_activate(move |_, _| {
            if let Some(controls) = weak.upgrade() {
                controls.discard_edits();
                controls.restore_focus();
                if let Some(on_discard) = controls.on_discard.borrow().as_ref() {
                    on_discard(());
                }
            }
        });

        let weak = Rc::downgrade(self);
        self.apply_action.connect_activate(move |action, _| {
            if let Some(controls) = weak.upgrade() {
                // Voltam a responder quando o teclado for relido.
                controls.writing.set(true);
                action.set_enabled(false);
                controls.discard_action.set_enabled(false);
                controls.page.set_sensitive(false);
                on_apply(controls.request());
            }
        });

        let weak = Rc::downgrade(self);
        self.page.connect_root_notify(move |page| {
            let Some(window) = page.root().and_downcast::<gtk::Window>() else {
                return;
            };
            let weak = weak.clone();
            window.connect_focus_widget_notify(move |window| {
                if let Some(controls) = weak.upgrade()
                    && let Some(focus) = gtk::prelude::GtkWindowExt::focus(window)
                    && !Self::is_button(&focus)
                {
                    controls.last_focus.set(Some(&focus));
                }
            });
        });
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
        bar.pack_start(&copy(&self.discard, &[]));
        bar.pack_end(&copy(&self.apply, &["suggested-action"]));
        self.discard
            .bind_property("visible", &bar, "revealed")
            .sync_create()
            .build();
        bar
    }

    /// Se um pedido foi enviado e o teclado ainda não foi relido.
    pub fn is_writing(&self) -> bool {
        self.writing.get()
    }

    /// Libera os controles depois de uma gravação, que pode ter falhado ou sido
    /// interrompida.
    fn release(&self) {
        let wrote = self.writing.replace(false);
        self.page.set_sensitive(true);
        self.render();
        if wrote {
            self.restore_focus();
        }
    }

    /// Desativar ou ocultar o controle em foco o deixa sem foco: volta ao último
    /// usado. Se o usuário já foi para outro lugar, não muda nada.
    fn restore_focus(&self) {
        let Some(window) = self.page.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let usable = |widget: &gtk::Widget| widget.is_mapped() && widget.is_sensitive();
        if gtk::prelude::GtkWindowExt::focus(&window)
            .is_some_and(|focus| usable(&focus) && !Self::is_button(&focus))
        {
            return;
        }
        let restored = self
            .last_focus
            .upgrade()
            .filter(usable)
            .is_some_and(|widget| widget.grab_focus());
        // O controle pode ter sumido, como a cor em um efeito com cores próprias.
        if !restored && self.page.is_mapped() {
            self.page.child_focus(gtk::DirectionType::TabForward);
        }
    }

    fn edit(&self, change: impl FnOnce(&mut Change)) {
        if !self.updating.get() {
            self.draft.borrow_mut().edit(change);
            self.render();
        }
    }

    /// Uma cor escolhida à mão deixa de seguir a do sistema.
    fn edit_color(&self, color: Rgb) {
        if !self.updating.get() {
            self.set_synced(false);
            self.show_color(color);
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
        self.draft.borrow().pending()
    }

    /// Cor que deve prevalecer sobre a escolhida: a do sistema, se a opção estiver ligada.
    fn follow(&self) -> Option<Rgb> {
        self.accent.get().color().filter(|_| self.synced.get())
    }

    fn set_synced(&self, on: bool) {
        if self.synced.replace(on) != on {
            (self.on_sync)(on);
        }
        self.draft.borrow_mut().set_follow(self.follow());
    }

    /// Se o teclado e a cor do sistema já são conhecidos e nada está sendo gravado.
    pub fn is_ready(&self) -> bool {
        self.draft.borrow().applied().is_some()
            && self.accent.get() != Accent::Checking
            && self.page.is_sensitive()
    }

    /// Ajuste que leva a cor do sistema ao teclado, se a opção estiver ligada.
    ///
    /// Com os LEDs desligados ou em um efeito com cores próprias, não há nada a
    /// acompanhar.
    pub fn sync_change(&self) -> Option<Change> {
        self.draft.borrow().follow_change()
    }

    /// Sem uma cor do sistema, a opção fica desativada e explica o motivo. Ela
    /// continua ligada se a preferência estiver salva, porque será retomada.
    pub fn set_accent(&self, accent: Accent) {
        self.accent.set(accent);
        self.draft.borrow_mut().set_follow(self.follow());
        self.sync.set_sensitive(accent.color().is_some());
        self.sync.set_subtitle(accent_description(accent));
        self.render();
    }

    /// Fica com o que está no teclado, sem os ajustes nem a cor do sistema.
    pub fn keep_current(&self) {
        self.set_synced(false);
        self.offer(Change::default());
    }

    /// Recebe o estado lido do teclado, mantendo os ajustes ainda não gravados.
    pub fn update(&self, lighting: &Lighting) {
        self.draft.borrow_mut().set_applied(*lighting);
        self.remembered.set(true);
        self.release();
    }

    /// Estado a mostrar enquanto o teclado não estiver conectado: o último
    /// lido ou, sem ele, o padrão.
    pub fn set_known(&self, lighting: Option<Lighting>) {
        self.remembered.set(lighting.is_some());
        self.draft
            .borrow_mut()
            .set_known(lighting.unwrap_or_else(Lighting::fallback));
        self.render();
    }

    /// Oferece ajustes para aplicar, sem gravar. Só valem os que diferem do teclado.
    pub fn offer(&self, change: Change) {
        self.draft.borrow_mut().set_edits(change);
        self.render();
    }

    /// Volta os controles e a prévia ao que está no teclado. Se a cor do sistema
    /// ainda estiver diferente, deixa de segui-la, como ao escolher outra cor.
    pub fn discard_edits(&self) {
        let following = {
            let mut draft = self.draft.borrow_mut();
            draft.discard();
            draft.is_dirty()
        };
        if following {
            self.set_synced(false);
            self.draft.borrow_mut().discard();
        }
        self.render();
    }

    /// Ajustes ainda não aplicados.
    pub fn edits(&self) -> Change {
        self.draft.borrow().edits()
    }

    pub fn has_edits(&self) -> bool {
        self.draft.borrow().is_dirty()
    }

    /// O cabo foi conectado, e o estado ainda está sendo lido.
    pub fn set_reading(&self, reading: bool) {
        if self.reading.replace(reading) != reading {
            self.render();
        }
    }

    #[cfg(test)]
    pub fn keyboard_subtitle(&self) -> String {
        self.keyboard_row.subtitle().unwrap_or_default().into()
    }

    /// Sem o teclado, mostra o último estado lido. Os ajustes continuam, mas só
    /// podem ser aplicados quando ele for conectado pelo cabo.
    pub fn disconnect(&self) {
        self.draft.borrow_mut().disconnect();
        // Uma gravação interrompida não volta a liberar os controles sozinha.
        self.release();
    }

    /// Em uma revisão em que os efeitos não foram testados, só a cor fixa pode ser
    /// escolhida.
    pub fn set_effects_allowed(&self, allowed: bool) {
        if self.effects_allowed.replace(allowed) != allowed {
            self.draft.borrow_mut().set_effects_allowed(allowed);
            self.render();
        }
    }

    /// Mostra nos controles o estado lido com os ajustes por cima.
    fn render(&self) {
        self.updating.set(true);
        self.sync.set_active(self.synced.get());
        self.updating.set(false);
        // Copiado antes de mexer nos controles, que avisam quando mudam.
        let (applied, preview, style, dirty, connected) = {
            let draft = self.draft.borrow();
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

        self.updating.set(true);
        self.power.set_active(on);
        let effects_allowed = self.effects_allowed.get();
        self.power.set_subtitle(if on && style.is_none() && !effects_allowed {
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
        let unknown = self.styles.len() as u32;
        let has_unknown = self.effect_names.n_items() > unknown;
        if applied.mode == Mode::Other && !has_unknown {
            self.effect_names
                .append(tr("Other Keyboard Mode", "Outro modo do teclado"));
        }
        self.effect.set_selected(
            style
                .and_then(|style| self.styles.iter().position(|item| *item == style))
                .map_or(unknown, |index| index as u32),
        );
        if applied.mode != Mode::Other && has_unknown {
            self.effect_names.remove(unknown);
        }
        self.effect.set_sensitive(effects_allowed);
        self.effect.set_subtitle(match style {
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
        self.colors.set_visible(accepts_color);
        self.multicolor_cell.set_visible(is_effect);
        // Com o multicolorido são 11, em duas linhas parecidas.
        self.grid
            .set_max_children_per_line(if is_effect { 6 } else { 10 });
        for (button, preset) in &self.presets {
            button.set_active(color == Some(*preset));
        }
        self.multicolor.set_active(multicolor);
        if let Some(color) = color {
            self.custom.set_rgba(&to_rgba(color));
        }
        self.brightness_row.set_sensitive(on && style.is_some());
        self.speed_row.set_sensitive(on);
        self.speed_row.set_visible(is_effect);
        self.brightness.set_value(f64::from(shown.brightness));
        self.speed.set_value(f64::from(shown.speed) + 1.0);
        let reacting = self.reacting.get();
        let writing = self.writing.get();
        self.apply_action
            .set_enabled(dirty && connected && !reacting && !writing);
        self.discard_action.set_enabled(dirty && !writing);
        self.apply.set_tooltip_text(Some(if reacting {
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
        self.keyboard_row
            .set_subtitle(match (connected, self.remembered.get()) {
                _ if self.reading.get() => tr("Reading the keyboard…", "Lendo o teclado…"),
                (true, _) => tr("Connected by USB cable", "Conectado pelo cabo USB"),
                // O motivo aparece no aviso acima da prévia.
                (false, true) => tr(
                    "Showing the last known state",
                    "Mostrando o último estado conhecido",
                ),
                (false, false) => tr("Showing the default state", "Mostrando o estado padrão"),
            });
        self.show_dirty(dirty);
        self.updating.set(false);
    }

    fn show_dirty(&self, dirty: bool) {
        self.discard.set_visible(dirty);
        if let Some(on_dirty) = self.on_dirty.borrow().as_ref() {
            on_dirty(dirty);
        }
    }

    /// `on_dirty` recebe se há ajustes não aplicados, a cada mudança.
    pub fn connect_dirty(&self, on_dirty: impl Fn(bool) + 'static) {
        self.on_dirty.replace(Some(Box::new(on_dirty)));
    }

    /// `on_still` recebe o estado mostrado na prévia sem a reação ao áudio.
    pub fn connect_still(&self, on_still: impl Fn(Lighting) + 'static) {
        if let Some(lighting) = self.still.get() {
            on_still(lighting);
        }
        self.on_still.replace(Some(Box::new(on_still)));
    }

    /// `on_discard` é chamada depois que o usuário descarta os ajustes.
    pub fn connect_discard(&self, on_discard: impl Fn() + 'static) {
        self.on_discard
            .replace(Some(Box::new(move |()| on_discard())));
    }

    fn show_still(&self, lighting: Lighting) {
        self.still.set(Some(lighting));
        if !self.reacting.get() {
            self.preview.set_scene(StaticScene::new(lighting));
        }
        if let Some(on_still) = self.on_still.borrow().as_ref() {
            on_still(lighting);
        }
    }

    /// Quadro da reação ao áudio no teclado agora, ou `None` quando ela parou.
    /// Enquanto ela envia, a prévia mostra o quadro e nada pode ser aplicado.
    pub fn show_live(&self, frame: Option<Frame>) {
        let reacting = frame.is_some();
        let changed = self.reacting.replace(reacting) != reacting;
        match frame {
            Some(frame) => self.preview.show_live(frame),
            None => {
                if let Some(lighting) = self.still.get() {
                    self.preview.set_scene(StaticScene::new(lighting));
                }
            }
        }
        if changed {
            self.render();
        }
    }

    #[cfg(test)]
    pub fn is_reacting(&self) -> bool {
        self.reacting.get()
    }
}

/// Controle com uma marca em cada posição possível, do menor ao maior.
fn scale_row(title: &str, max: f64) -> (adw::ActionRow, gtk::Scale) {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1.0, max, 1.0);
    // O valor desenhado pelo próprio controle encosta no botão na posição máxima.
    scale.set_draw_value(false);
    scale.set_round_digits(0);
    let mut value = 1.0;
    while value <= max {
        scale.add_mark(value, gtk::PositionType::Bottom, None);
        value += 1.0;
    }
    // Deixa espaço para o título inteiro em 360 px com texto a 150%.
    scale.set_width_request(150);
    scale.set_hexpand(true);
    scale.update_property(&[gtk::accessible::Property::Label(title)]);
    let row = adw::ActionRow::builder()
        .title(title)
        // O foco fica no controle, sem uma segunda parada na linha.
        .focusable(false)
        .build();
    // O leitor de tela já diz o valor do controle.
    let label = gtk::Label::builder()
        .css_classes(["numeric", "dim-label"])
        .width_chars(1)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    scale
        .adjustment()
        .bind_property("value", &label, "label")
        .transform_to(|_, value: f64| Some(format!("{value:.0}")))
        .sync_create()
        .build();
    row.add_suffix(&scale);
    row.add_suffix(&label);
    (row, scale)
}

#[cfg(test)]
pub mod tests {
    use gf75_core::Settings;

    use super::*;
    use crate::color_section::PRESETS;

    impl LightingPage {
        /// Iluminação mostrada na prévia, com os ajustes.
        pub fn preview_lighting(&self) -> Option<Lighting> {
            self.draft.borrow().preview()
        }
    }

    /// Desconecta e descarta, para começar cada caso do zero.
    fn forget(controls: &LightingPage) {
        controls.disconnect();
        controls.draft.borrow_mut().discard();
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
        let on_sync = move |on| record_sync.set(Some(on));
        let controls = LightingPage::new(false, on_sync, move |change| {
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
                .brightness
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
            assert!(controls.draft.borrow().edits().is_empty());
            assert!(!controls.apply_action.is_enabled());
        }
        assert!(controls.presets[2].0.is_active());

        // Nada é enviado antes de "Aplicar", e tudo vai em um só pedido.
        controls.presets[5].0.emit_clicked();
        controls.custom.set_rgba(&to_rgba(blue));
        for value in [8.2, 6.0, 3.6] {
            move_to(value);
        }
        // Reler o teclado não desfaz os ajustes.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        assert_eq!(controls.brightness.value(), 4.0);
        assert_eq!(sent.take(), []);
        controls.apply_action.activate(None);
        let expected = Change {
            style: Some(Style::Fixed),
            color: Some(blue),
            brightness: Some(4),
            ..Change::default()
        };
        assert_eq!(sent.take(), [expected]);
        assert!(!controls.apply_action.is_enabled() && !controls.page.is_sensitive());

        // Se falhar, os ajustes continuam prontos para tentar de novo.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        assert_eq!(controls.request(), expected);
        assert!(controls.apply_action.is_enabled() && controls.page.is_sensitive());

        controls.update(&lighting(Mode::Fixed, Some(blue), 4));
        assert!(controls.draft.borrow().edits().is_empty());
        assert!(!controls.apply_action.is_enabled());

        // Voltar ao valor do teclado também limpa o ajuste.
        controls.power.set_active(false);
        assert!(controls.apply_action.is_enabled());
        controls.power.set_active(true);
        assert!(!controls.apply_action.is_enabled());

        // Com os LEDs apagados ou em outro efeito, escolher a cor os liga.
        controls.update(&lighting(Mode::Off, Some(blue), 4));
        controls.presets[0].0.emit_clicked();
        assert!(controls.power.is_active());
        assert_eq!(controls.draft.borrow().edits().power, Some(true));
        // Desligar de novo mantém a cor escolhida, mas não liga os LEDs.
        controls.power.set_active(false);
        assert_eq!(controls.draft.borrow().edits().power, Some(false));
        assert_eq!(controls.draft.borrow().edits().color, Some(PRESETS[0].1));
        forget(&controls);
        controls.update(&lighting(Mode::Other, Some(PRESETS[0].1), 4));
        assert!(!controls.presets[0].0.is_active());
        assert!(!controls.brightness_row.is_sensitive());
        controls.presets[0].0.emit_clicked();
        assert_eq!(controls.draft.borrow().edits().color, Some(PRESETS[0].1));
        assert!(controls.brightness_row.is_sensitive());

        // Desconectar mantém os ajustes, mas não deixa aplicar.
        controls.presets[0].0.emit_clicked();
        controls.disconnect();
        assert!(controls.has_edits() && !controls.apply_action.is_enabled());
        assert!(controls.discard.is_visible() && controls.page.is_sensitive());
        assert!(
            controls.presets[0].0.is_active(),
            "a prévia continua com o ajuste"
        );
        controls.update(&lighting(Mode::Fixed, Some(blue), 4));
        assert!(controls.apply_action.is_enabled());
        forget(&controls);
        controls.update(&lighting(Mode::Fixed, Some(blue), 4));
        assert!(controls.draft.borrow().edits().is_empty());

        // A última escolha só é oferecida no que difere do teclado.
        let choice = Change {
            color: Some(blue),
            brightness: Some(7),
            ..Change::default()
        };
        controls.offer(choice);
        assert!(controls.apply_action.is_enabled());
        assert_eq!(controls.draft.borrow().edits().color, None);
        assert_eq!(controls.brightness.value(), 7.0);
        controls.offer(Change::default());
        assert!(!controls.has_edits());
        controls.update(&lighting(Mode::Off, None, 7));
        controls.offer(choice);
        assert_eq!(
            controls.draft.borrow().edits().power,
            Some(false),
            "não liga os LEDs"
        );
        forget(&controls);

        // Sem cor do sistema, a opção não pode ser usada e o resto funciona.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        let mut reasons = Vec::new();
        for accent in MISSING {
            controls.set_accent(accent);
            assert!(!controls.sync.is_sensitive() && !controls.sync.is_active());
            reasons.push(controls.sync.subtitle().unwrap());
            assert!(!controls.has_edits() && controls.page.is_sensitive());
            controls.presets[5].0.emit_clicked();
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
        assert!(controls.sync.is_sensitive() && !controls.has_edits());
        controls.sync.set_active(true);
        assert_eq!(synced.take(), Some(true));
        assert_eq!(controls.draft.borrow().edits().color, Some(blue));
        controls.presets[5].0.emit_clicked();
        assert_eq!(synced.take(), Some(false));
        assert!(!controls.sync.is_active());
        assert_eq!(controls.draft.borrow().edits().color, Some(PRESETS[5].1));

        // Desligar a opção volta à cor do teclado.
        controls.sync.set_active(true);
        controls.sync.set_active(false);
        assert_eq!(synced.take(), Some(false));
        assert!(!controls.has_edits());

        // Perder o portal não apaga a preferência.
        controls.sync.set_active(true);
        synced.take();
        forget(&controls);
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        for accent in MISSING {
            controls.set_accent(accent);
            assert!(controls.sync.is_active() && !controls.sync.is_sensitive());
            assert!(!controls.has_edits(), "sem a cor, nada a aplicar");
            assert_eq!(controls.sync_change(), None);
            controls.set_accent(Accent::Available(blue));
            assert!(controls.sync.is_active() && controls.sync.is_sensitive());
            assert_eq!(synced.take(), None);
        }

        // Escolher outra cor deixa de seguir a do sistema, mesmo sem ela.
        controls.set_accent(Accent::Unsupported);
        controls.presets[5].0.emit_clicked();
        assert!(!controls.sync.is_active());
        assert_eq!(synced.take(), Some(false));
        controls.set_accent(Accent::Available(blue));
        assert!(!controls.sync.is_active());
        assert_eq!(controls.edits().color, Some(PRESETS[5].1));
        controls.discard_edits();
        controls.sync.set_active(true);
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
        assert!(!controls.discard.is_visible());
        controls.presets[5].0.emit_clicked();
        move_to(3.0);
        assert!(controls.discard.is_visible() && controls.apply_action.is_enabled());
        assert_eq!(dirty.take(), Some(true));

        // Com a reação ao áudio enviando quadros, nada pode ser aplicado.
        let live = Frame::off(&Layout::f75(), gf75_core::Accuracy::Exact);
        controls.show_live(Some(live.clone()));
        assert!(controls.is_reacting());
        assert!(!controls.apply_action.is_enabled());
        assert_eq!(controls.preview.current_frame(), Some(live));
        controls.show_live(None);
        assert!(controls.apply_action.is_enabled());
        assert_ne!(
            controls.preview.current_frame(),
            Some(Frame::off(&Layout::f75(), gf75_core::Accuracy::Exact))
        );

        controls.discard_action.activate(None);
        assert!(!controls.has_edits());
        assert!(!controls.discard.is_visible() && !controls.apply_action.is_enabled());
        assert_eq!(dirty.take(), Some(false));
        assert!(controls.presets[2].0.is_active());
        assert_eq!(controls.brightness.value(), 9.0);

        // Com a cor do sistema diferente, descartar deixa de segui-la.
        controls.sync.set_active(true);
        assert_eq!(synced.take(), Some(true));
        assert!(controls.has_edits());
        controls.discard_action.activate(None);
        assert!(!controls.has_edits() && !controls.sync.is_active());
        assert_eq!(synced.take(), Some(false));

        // Durante a gravação, não dá para descartar.
        controls.presets[5].0.emit_clicked();
        controls.apply_action.activate(None);
        assert!(!controls.discard_action.is_enabled());
        assert_eq!(sent.take().len(), 1);
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[5].1), 9));
        assert!(!controls.discard_action.is_enabled() && !controls.discard.is_visible());

        // Sem o teclado, a origem do estado mostrado aparece na primeira linha.
        let connected = controls.keyboard_row.subtitle().unwrap();
        controls.disconnect();
        assert_ne!(controls.keyboard_row.subtitle().unwrap(), connected);
        let remembered = controls.keyboard_row.subtitle().unwrap();
        controls.set_known(None);
        assert_ne!(controls.keyboard_row.subtitle().unwrap(), remembered);
        // Uma gravação interrompida pela desconexão libera os controles.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[5].1), 9));
        controls.presets[0].0.emit_clicked();
        controls.apply_action.activate(None);
        assert_eq!(sent.take().len(), 1);
        controls.disconnect();
        assert!(controls.page.is_sensitive() && controls.discard_action.is_enabled());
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
            let index = controls.styles.iter().position(|s| Some(*s) == wanted);
            controls.effect.set_selected(index.unwrap() as u32);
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
        assert_eq!(controls.styles[1..], validated);

        // Escolher um efeito mostra os ajustes dele e descarta os do anterior.
        reset(state(Mode::Fixed, None));
        assert!(!controls.speed_row.is_visible() && !controls.multicolor_cell.is_visible());
        controls.presets[5].0.emit_clicked();
        pick(style(6));
        assert_eq!(controls.brightness.value(), 7.0);
        assert_eq!(controls.speed.value(), 4.0);
        assert!(controls.speed_row.is_visible() && controls.multicolor.is_active());
        let _: bool = controls
            .speed
            .emit_by_name("change-value", &[&gtk::ScrollType::Jump, &1.0]);
        controls.apply_action.activate(None);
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
        assert!(controls.presets[0].0.is_active());
        controls.multicolor.emit_clicked();
        assert!(controls.request().multicolor && controls.multicolor.is_active());
        controls.presets[3].0.emit_clicked();
        assert!(!controls.request().multicolor);
        assert_eq!(controls.request().color, Some(PRESETS[3].1));
        controls.presets[0].0.emit_clicked();
        assert!(!controls.has_edits());

        // Voltar ao efeito aceso ou à cor fixa.
        pick(style(3));
        pick(style(6));
        assert!(!controls.has_edits());
        pick(Some(Style::Fixed));
        assert_eq!(controls.request().style, Some(Style::Fixed));

        // Desligado, lembra o efeito; ligar de novo o seleciona.
        reset(state(Mode::Effect(effect(6)), Some(red)));
        controls.power.set_active(false);
        let off = Change {
            power: Some(false),
            ..Change::default()
        };
        assert_eq!(controls.request(), off);
        controls.update(&state(Mode::Off, Some(red)));
        assert!(!controls.has_edits());
        assert_eq!(controls.draft.borrow().style(), style(6));
        controls.power.set_active(true);
        let on = Change {
            power: Some(true),
            style: style(6),
            ..Change::default()
        };
        assert_eq!(controls.request(), on);
        controls.power.set_active(false);
        assert!(!controls.has_edits());
        pick(Some(Style::Fixed));
        assert_eq!(controls.request().style, Some(Style::Fixed));
        assert_eq!(controls.request().power, Some(true));

        // A cor do sistema também vale para os efeitos que aceitam cor.
        controls.set_accent(Accent::Available(blue));
        reset(state(Mode::Effect(effect(6)), Some(red)));
        controls.sync.set_active(true);
        let follow = Change {
            style: style(6),
            color: Some(blue),
            ..Change::default()
        };
        assert_eq!(controls.request(), follow);
        assert_eq!(controls.sync_change(), Some(follow));
        controls.multicolor.emit_clicked();
        assert!(!controls.synced.get());

        // Nos que têm cores próprias, a cor some e a preferência continua.
        controls.sync.set_active(true);
        for number in [3, 15, 16, 17] {
            forget(controls);
            controls.update(&state(Mode::Effect(effect(number)), None));
            assert!(!controls.has_edits() && !controls.colors.is_visible());
            assert_eq!(controls.sync_change(), None);
            assert!(controls.synced.get());
        }
        controls.set_synced(false);

        // Um modo desconhecido tem um item próprio, que some depois.
        reset(state(Mode::Other, None));
        let unknown = controls.styles.len() as u32;
        assert_eq!(controls.effect.selected(), unknown);
        pick(Some(Style::Fixed));
        assert_eq!(controls.request().style, Some(Style::Fixed));
        controls.effect.set_selected(unknown);
        assert!(!controls.has_edits());
        reset(state(Mode::Fixed, None));
        assert_eq!(controls.effect_names.n_items(), unknown);
        assert_eq!(controls.effect.selected(), 0);

        // Em uma revisão não testada, os efeitos ficam desativados, com o motivo,
        // e a prévia e a cor continuam funcionando.
        pick(style(6));
        controls.set_effects_allowed(false);
        assert!(!controls.has_edits() && !controls.effect.is_sensitive());
        assert!(!controls.effect.subtitle().unwrap().is_empty());
        controls.update(&state(Mode::Other, None));
        controls.presets[3].0.emit_clicked();
        assert_eq!(controls.request().style, Some(Style::Fixed));
        assert_eq!(controls.preview_lighting().unwrap().mode, Mode::Fixed);
        assert!(controls.apply_action.is_enabled());
        reset(state(Mode::Fixed, None));
        controls.set_effects_allowed(true);
        assert!(controls.effect.is_sensitive());
        assert_eq!(controls.effect.subtitle().as_deref(), Some(""));
        assert_eq!(sent.take(), []);
    }
}
