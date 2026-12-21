// SPDX-License-Identifier: GPL-3.0-or-later

//! Controles de cor, brilho e liga/desliga.
//!
//! Os ajustes ficam só na janela até o usuário clicar em tr("Apply", "Aplicar").

use std::cell::Cell;
use std::f64::consts::TAU;
use std::rc::Rc;

use adw::prelude::*;
use gf75_core::{Change, Lighting, Mode, Rgb};
use gtk::{gdk, glib};

use crate::accent::Accent;
use crate::i18n::tr;

/// Cores puras, que ficam mais fiéis nos LEDs. Com exceção de laranja, roxo e
/// rosa, todas já existem na paleta de fábrica do teclado.
const PRESETS: [((&str, &str), Rgb); 10] = [
    (("Red", "Vermelho"), Rgb::new(0xff, 0x00, 0x00)),
    (("Orange", "Laranja"), Rgb::new(0xff, 0x60, 0x00)),
    (("Yellow", "Amarelo"), Rgb::new(0xff, 0xff, 0x00)),
    (("Green", "Verde"), Rgb::new(0x00, 0xff, 0x00)),
    (("Cyan", "Ciano"), Rgb::new(0x00, 0xff, 0xff)),
    (("Blue", "Azul"), Rgb::new(0x00, 0x00, 0xff)),
    (("Purple", "Roxo"), Rgb::new(0x80, 0x00, 0xff)),
    (("Magenta", "Magenta"), Rgb::new(0xff, 0x00, 0xff)),
    (("Pink", "Rosa"), Rgb::new(0xff, 0x40, 0x80)),
    (("White", "Branco"), Rgb::new(0xff, 0xff, 0xff)),
];

pub struct Controls {
    pub page: adw::PreferencesPage,
    /// Fica na barra de título.
    pub apply: gtk::Button,
    power: adw::SwitchRow,
    sync: adw::SwitchRow,
    presets: Vec<(gtk::ToggleButton, Rgb)>,
    custom: gtk::ColorDialogButton,
    brightness_row: adw::ActionRow,
    brightness: gtk::Scale,
    /// Último estado lido do teclado.
    saved: Cell<Option<Lighting>>,
    /// Ajustes ainda não gravados.
    edits: Cell<Change>,
    /// Se a cor deve seguir a do sistema. Vale só quando há uma cor em `accent`.
    synced: Cell<bool>,
    accent: Cell<Accent>,
    /// Ignora os avisos dos controles enquanto o estado é mostrado neles.
    updating: Cell<bool>,
    on_sync: Box<dyn Fn(bool)>,
}

impl Controls {
    /// `on_sync` avisa quando o usuário liga ou desliga a cor do sistema.
    pub fn new(
        synced: bool,
        on_sync: impl Fn(bool) + 'static,
        on_apply: impl Fn(Change) + 'static,
    ) -> Rc<Self> {
        let power = adw::SwitchRow::builder()
            .title(tr("Lighting", "Iluminação"))
            .build();

        let sync = adw::SwitchRow::builder()
            .title(tr("Use System Color", "Usar Cor do Sistema"))
            .build();

        let grid = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .min_children_per_line(5)
            .max_children_per_line(10)
            .homogeneous(true)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        let mut presets: Vec<(gtk::ToggleButton, Rgb)> = Vec::new();
        for ((english, portuguese), color) in PRESETS {
            let name = tr(english, portuguese);
            let button = gtk::ToggleButton::builder()
                .tooltip_text(name)
                .css_classes(["circular", "flat"])
                .halign(gtk::Align::Center)
                .build();
            button.update_property(&[gtk::accessible::Property::Label(name)]);
            button.set_child(Some(&swatch(color, &button)));
            button.set_group(presets.first().map(|(first, _)| first));
            grid.append(&button);
            presets.push((button, color));
        }
        // O foco fica nos botões, não nas células que os contêm.
        let mut cell = grid.first_child();
        while let Some(widget) = cell {
            widget.set_focusable(false);
            cell = widget.next_sibling();
        }

        let custom = gtk::ColorDialogButton::builder()
            .dialog(
                &gtk::ColorDialog::builder()
                    .title(tr("Choose Color", "Escolher Cor"))
                    .with_alpha(false)
                    .build(),
            )
            .valign(gtk::Align::Center)
            .build();
        let custom_row = adw::ActionRow::builder()
            .title(tr("Other Color", "Outra Cor"))
            .activatable_widget(&custom)
            .build();
        custom_row.add_suffix(&custom);

        let brightness = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1.0, 9.0, 1.0);
        brightness.set_draw_value(true);
        brightness.set_value_pos(gtk::PositionType::Left);
        brightness.set_width_request(200);
        brightness.set_hexpand(true);
        brightness.update_property(&[gtk::accessible::Property::Label(tr("Brightness", "Brilho"))]);
        let brightness_row = adw::ActionRow::builder()
            .title(tr("Brightness", "Brilho"))
            .build();
        brightness_row.add_suffix(&brightness);

        let keyboard = adw::PreferencesGroup::new();
        keyboard.add(
            &adw::ActionRow::builder()
                .title("Aula F75")
                .subtitle(tr("Connected by USB cable", "Conectado pelo cabo USB"))
                .build(),
        );
        keyboard.add(&power);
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

        let page = adw::PreferencesPage::new();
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
            .sensitive(false)
            .build();

        let controls = Rc::new(Self {
            page,
            apply,
            power,
            sync,
            presets,
            custom,
            brightness_row,
            brightness,
            saved: Cell::default(),
            edits: Cell::default(),
            synced: Cell::new(synced),
            accent: Cell::default(),
            updating: Cell::default(),
            on_sync: Box::new(on_sync),
        });
        controls.connect(on_apply);
        controls.set_accent(Accent::Loading);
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
        self.apply.connect_clicked(move |button| {
            if let Some(controls) = weak.upgrade() {
                // Voltam a responder quando o teclado for relido.
                button.set_sensitive(false);
                controls.page.set_sensitive(false);
                on_apply(controls.edits.get());
            }
        });
    }

    fn edit(&self, change: impl FnOnce(&mut Change)) {
        if !self.updating.get() {
            let mut edits = self.edits.get();
            change(&mut edits);
            self.edits.set(edits);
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
            edits.power = Some(true);
        });
    }

    fn set_synced(&self, on: bool) {
        if self.synced.replace(on) != on {
            (self.on_sync)(on);
        }
    }

    /// Se o teclado e a cor do sistema já são conhecidos.
    pub fn is_ready(&self) -> bool {
        self.saved.get().is_some() && self.accent.get() != Accent::Loading
    }

    /// Ajuste que leva a cor do sistema ao teclado, se a opção estiver ligada.
    ///
    /// Com os LEDs desligados ou em um efeito escolhido no próprio teclado, não
    /// há nada a acompanhar.
    pub fn sync_change(&self) -> Option<Change> {
        let color = self.accent.get().color().filter(|_| self.synced.get())?;
        let saved = self.saved.get()?;
        (saved.mode == Mode::Fixed && saved.color != Some(color)).then(|| Change {
            color: Some(color),
            ..Change::default()
        })
    }

    /// Sem uma cor do sistema, a opção fica desativada e explica o motivo.
    pub fn set_accent(&self, accent: Accent) {
        self.accent.set(accent);
        self.sync.set_sensitive(accent.color().is_some());
        self.sync.set_subtitle(match accent {
            Accent::Color(_) => tr(
                "Follows the accent color chosen in Settings",
                "Segue a cor de destaque definida nas Configurações",
            ),
            Accent::Loading => tr(
                "Checking the accent color…",
                "Consultando a cor de destaque…",
            ),
            Accent::Unset => tr(
                "The system does not provide an accent color",
                "O sistema não informa uma cor de destaque",
            ),
            Accent::Unavailable => tr(
                "The system portal, which provides the accent color, is not available",
                "O portal do sistema, que informa a cor de destaque, não está disponível",
            ),
        });
        self.render();
    }

    /// Fica com o que está no teclado, sem os ajustes nem a cor do sistema.
    pub fn keep_current(&self) {
        self.set_synced(false);
        self.offer(Change::default());
    }

    /// Recebe o estado lido do teclado, mantendo os ajustes ainda não gravados.
    pub fn update(&self, lighting: &Lighting) {
        self.saved.set(Some(*lighting));
        self.page.set_sensitive(true);
        self.render();
    }

    /// Oferece ajustes para aplicar, sem gravar. Só valem os que diferem do teclado.
    pub fn offer(&self, change: Change) {
        self.edits.set(change);
        self.render();
    }

    pub fn has_edits(&self) -> bool {
        !self.edits.get().is_empty()
    }

    /// Descarta os ajustes não gravados, por exemplo ao desconectar.
    pub fn reset(&self) {
        self.saved.set(None);
        self.edits.set(Change::default());
        self.apply.set_sensitive(false);
    }

    /// Mostra nos controles o estado lido com os ajustes por cima.
    fn render(&self) {
        let accent = self.accent.get().color().filter(|_| self.synced.get());
        self.updating.set(true);
        self.sync.set_active(accent.is_some());
        self.updating.set(false);
        let Some(saved) = self.saved.get() else {
            return;
        };
        let saved_on = saved.mode != Mode::Off;
        // Em outro efeito, a cor guardada não é a que os LEDs mostram.
        let saved_color = saved.color.filter(|_| saved.mode != Mode::Other);

        // Um ajuste igual ao que já está no teclado deixa de ser ajuste.
        let mut edits = self.edits.get();
        edits.color = accent
            .or(edits.color)
            .filter(|color| Some(*color) != saved_color);
        let on = edits.power.unwrap_or(saved_on);
        // Uma cor sozinha ligaria os LEDs, então "desligado" precisa ir junto.
        let keep_off = !on && edits.color.is_some();
        edits.power = (on != saved_on || keep_off).then_some(on);
        edits.brightness = edits.brightness.filter(|level| *level != saved.brightness);
        self.edits.set(edits);

        let color = edits.color.or(saved_color);
        let other_effect = saved.mode == Mode::Other && edits.color.is_none();

        self.updating.set(true);
        self.power.set_active(on);
        self.power.set_subtitle(if on && other_effect {
            tr(
                "A keyboard effect is in use. Choosing a color replaces it.",
                "Um efeito do teclado está em uso. Escolher uma cor o substitui.",
            )
        } else {
            ""
        });
        for (button, preset) in &self.presets {
            button.set_active(color == Some(*preset));
        }
        if let Some(color) = color {
            self.custom.set_rgba(&to_rgba(color));
        }
        self.brightness_row.set_sensitive(on && !other_effect);
        self.brightness
            .set_value(f64::from(edits.brightness.unwrap_or(saved.brightness)));
        self.apply.set_sensitive(!edits.is_empty());
        self.updating.set(false);
    }
}

fn to_rgba(color: Rgb) -> gdk::RGBA {
    let [r, g, b] = [color.r, color.g, color.b].map(|channel| f32::from(channel) / 255.0);
    gdk::RGBA::new(r, g, b, 1.0)
}

fn from_rgba(rgba: &gdk::RGBA) -> Rgb {
    let [r, g, b] = [rgba.red(), rgba.green(), rgba.blue()]
        .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8);
    Rgb::new(r, g, b)
}

/// Amostra decorativa, marcada quando o botão está ativo. O nome da cor fica nele.
fn swatch(color: Rgb, button: &gtk::ToggleButton) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(28)
        .content_height(28)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    let redraw = area.downgrade();
    button.connect_toggled(move |_| {
        if let Some(area) = redraw.upgrade() {
            area.queue_draw();
        }
    });
    let button = button.downgrade();
    area.set_draw_func(move |_, context, width, height| {
        let [r, g, b] = [color.r, color.g, color.b].map(|channel| f64::from(channel) / 255.0);
        let (x, y) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
        context.arc(x, y, x.min(y) - 0.5, 0.0, TAU);
        context.set_source_rgb(r, g, b);
        let _ = context.fill_preserve();
        // Contorno para as cores claras aparecerem no tema claro.
        context.set_source_rgba(0.0, 0.0, 0.0, 0.25);
        context.set_line_width(1.0);
        let _ = context.stroke();

        if button.upgrade().is_some_and(|button| button.is_active()) {
            // Preto ou branco, o que contrastar mais com a cor.
            let luminance = 0.299 * r + 0.587 * g + 0.114 * b;
            let ink = if luminance > 0.5 { 0.0 } else { 1.0 };
            context.set_source_rgb(ink, ink, ink);
            context.set_line_width(3.0);
            context.move_to(x - 6.0, y);
            context.line_to(x - 1.5, y + 4.5);
            context.line_to(x + 6.5, y - 4.5);
            let _ = context.stroke();
        }
    });
    area
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn converte_cores_sem_perda() {
        for value in 0..=u8::MAX {
            let color = Rgb::new(value, 255 - value, value / 2);
            assert_eq!(from_rgba(&to_rgba(color)), color);
        }
    }

    /// Chamado pelo teste com sessão gráfica, em `window`.
    pub fn check_controls() {
        let sent = Rc::new(Cell::new(Vec::new()));
        let record = sent.clone();
        let synced = Rc::new(Cell::new(None));
        let record_sync = synced.clone();
        let on_sync = move |on| record_sync.set(Some(on));
        let controls = Controls::new(false, on_sync, move |change| {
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
            assert!(controls.edits.get().is_empty());
            assert!(!controls.apply.is_sensitive());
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
        controls.apply.emit_clicked();
        let expected = Change {
            power: None,
            color: Some(blue),
            brightness: Some(4),
        };
        assert_eq!(sent.take(), [expected]);
        assert!(!controls.apply.is_sensitive() && !controls.page.is_sensitive());

        // Se falhar, os ajustes continuam prontos para tentar de novo.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        assert_eq!(controls.edits.get(), expected);
        assert!(controls.apply.is_sensitive() && controls.page.is_sensitive());

        controls.update(&lighting(Mode::Fixed, Some(blue), 4));
        assert!(controls.edits.get().is_empty());
        assert!(!controls.apply.is_sensitive());

        // Voltar ao valor do teclado também limpa o ajuste.
        controls.power.set_active(false);
        assert!(controls.apply.is_sensitive());
        controls.power.set_active(true);
        assert!(!controls.apply.is_sensitive());

        // Com os LEDs apagados ou em outro efeito, escolher a cor os liga.
        controls.update(&lighting(Mode::Off, Some(blue), 4));
        controls.presets[0].0.emit_clicked();
        assert!(controls.power.is_active());
        assert_eq!(controls.edits.get().power, Some(true));
        // Desligar de novo mantém a cor escolhida, mas não liga os LEDs.
        controls.power.set_active(false);
        assert_eq!(controls.edits.get().power, Some(false));
        assert_eq!(controls.edits.get().color, Some(PRESETS[0].1));
        controls.reset();
        controls.update(&lighting(Mode::Other, Some(PRESETS[0].1), 4));
        assert!(!controls.presets[0].0.is_active());
        assert!(!controls.brightness_row.is_sensitive());
        controls.presets[0].0.emit_clicked();
        assert_eq!(controls.edits.get().color, Some(PRESETS[0].1));
        assert!(controls.brightness_row.is_sensitive());

        controls.reset();
        controls.update(&lighting(Mode::Fixed, Some(blue), 4));
        assert!(controls.edits.get().is_empty(), "desconectar descarta");

        // A última escolha só é oferecida no que difere do teclado.
        let choice = Change {
            power: None,
            color: Some(blue),
            brightness: Some(7),
        };
        controls.offer(choice);
        assert!(controls.apply.is_sensitive());
        assert_eq!(controls.edits.get().color, None);
        assert_eq!(controls.brightness.value(), 7.0);
        controls.offer(Change::default());
        assert!(!controls.has_edits());
        controls.update(&lighting(Mode::Off, None, 7));
        controls.offer(choice);
        assert_eq!(controls.edits.get().power, Some(false), "não liga os LEDs");
        controls.reset();

        // Sem cor do sistema, a opção não pode ser usada e o resto funciona.
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        for accent in [Accent::Loading, Accent::Unset, Accent::Unavailable] {
            controls.set_accent(accent);
            assert!(!controls.sync.is_sensitive() && !controls.sync.is_active());
            assert!(!controls.sync.subtitle().unwrap().is_empty());
            assert!(!controls.has_edits() && controls.page.is_sensitive());
        }

        // Ligar a opção oferece a cor do sistema; escolher outra a desliga.
        controls.set_accent(Accent::Color(blue));
        assert!(controls.sync.is_sensitive() && !controls.has_edits());
        controls.sync.set_active(true);
        assert_eq!(synced.take(), Some(true));
        assert_eq!(controls.edits.get().color, Some(blue));
        controls.presets[5].0.emit_clicked();
        assert_eq!(synced.take(), Some(false));
        assert!(!controls.sync.is_active());
        assert_eq!(controls.edits.get().color, Some(PRESETS[5].1));

        // Desligar a opção volta à cor do teclado.
        controls.sync.set_active(true);
        controls.sync.set_active(false);
        assert_eq!(synced.take(), Some(false));
        assert!(!controls.has_edits());

        // Perder o portal não apaga a preferência.
        controls.sync.set_active(true);
        synced.take();
        controls.reset();
        controls.update(&lighting(Mode::Fixed, Some(PRESETS[2].1), 9));
        controls.set_accent(Accent::Unavailable);
        assert!(!controls.sync.is_active());
        controls.set_accent(Accent::Color(blue));
        assert!(controls.sync.is_active());
        assert_eq!(synced.take(), None);

        // Só acompanha uma cor fixa acesa e diferente.
        let follow = Some(Change {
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
    }
}
