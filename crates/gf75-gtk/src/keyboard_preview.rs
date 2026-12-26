// SPDX-License-Identifier: GPL-3.0-or-later

//! Desenho do teclado com a luz de cada tecla.
//!
//! O widget só desenha o [`Frame`] da cena recebida. Ele não fala com o teclado
//! nem conhece o protocolo.

use std::cell::{Cell, OnceCell, RefCell};
use std::time::Duration;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gf75_core::{Accuracy, Frame, Layout, Led, Rgb, Scene};
use gtk::{gdk, glib, graphene, gsk, pango};

use crate::i18n::{tr, tr_with};

/// Largura mínima, em pixels, para o desenho ainda ser reconhecível.
const MIN_WIDTH: i32 = 280;
const NATURAL_WIDTH: i32 = 640;
/// Altura das legendas, em u.
const LEGEND_SIZE: f32 = 0.32;
/// Margem das legendas, em u. Estreita e só à esquerda, para PgUp e PgDn caberem.
const LEGEND_INSET: f32 = 0.06;
/// Abaixo deste tamanho, em `sp`, as legendas somem. Quem amplia o texto do
/// sistema precisa delas maiores.
const MIN_LEGEND: f64 = 8.0;
/// Opacidade das bordas em alto contraste, para chegarem a 3:1 mesmo com a cor de
/// texto mais clara do Ubuntu.
pub const HIGH_CONTRAST_EDGE: f32 = 0.7;
/// Contraste mínimo da WCAG para texto pequeno.
const MIN_CONTRAST: f32 = 4.5;

/// Folga entre as teclas e arredondamento, em u.
const KEY_GAP: f32 = 0.08;
const KEY_RADIUS: f32 = 0.12;
/// Alcance do brilho em volta da tecla, em u.
const GLOW_RADIUS: f32 = 0.45;
const GLOW_SPREAD: f32 = 0.04;

/// Cores neutras do desenho, tiradas da cor do texto do tema.
struct Palette {
    case: gdk::RGBA,
    key: gdk::RGBA,
    knob: gdk::RGBA,
    /// Brilho no alto do knob.
    shine: gdk::RGBA,
    case_edge: gdk::RGBA,
    key_edge: gdk::RGBA,
    knob_edge: gdk::RGBA,
    /// O brilho aparece menos em fundo claro e é reforçado.
    glow: f32,
}

impl Palette {
    fn new(ink: &gdk::RGBA, high_contrast: bool) -> Self {
        let ink = ink.with_alpha(1.0);
        let dark = luminance(&ink) > 0.5;
        // O extremo oposto ao texto faz as vezes do fundo. As teclas precisam ser
        // opacas: senão, o brilho das vizinhas apareceria através delas.
        let paper = if dark {
            gdk::RGBA::BLACK
        } else {
            gdk::RGBA::WHITE
        };
        let tone = |amount: f32| mix(&paper, &ink, amount);
        let edge = |alpha: f32| {
            ink.with_alpha(if high_contrast {
                HIGH_CONTRAST_EDGE
            } else {
                alpha
            })
        };
        // As teclas são mais claras que o gabinete nos dois temas.
        let [case, key, knob] = if dark {
            [0.16, 0.24, 0.32]
        } else {
            [0.20, 0.05, 0.30]
        };
        Self {
            case: tone(case),
            key: tone(key),
            knob: tone(knob),
            shine: if dark { ink } else { paper },
            case_edge: edge(0.10),
            key_edge: edge(0.12),
            knob_edge: edge(0.18),
            glow: if dark { 0.85 } else { 1.0 },
        }
    }

    /// A tecla é translúcida: a luz passa por ela.
    fn cap(&self, led: &Led) -> gdk::RGBA {
        if led.is_lit() {
            let light = rgba(led.color, 1.0);
            mix(&self.key, &light, 0.15 + 0.35 * intensity(led.level))
        } else {
            self.key
        }
    }
}

/// Cor da legenda sobre `fill`: a do texto do tema ou, se ela não contrastar o
/// bastante com a luz da tecla, preto ou branco, dos quais um sempre contrasta.
fn legend_color(ink: &gdk::RGBA, fill: &gdk::RGBA) -> gdk::RGBA {
    if contrast(ink, fill) >= MIN_CONTRAST {
        return *ink;
    }
    if contrast(&gdk::RGBA::BLACK, fill) >= contrast(&gdk::RGBA::WHITE, fill) {
        gdk::RGBA::BLACK
    } else {
        gdk::RGBA::WHITE
    }
}

/// Contraste da WCAG entre um texto, que pode ser translúcido, e o fundo opaco.
fn contrast(text: &gdk::RGBA, fill: &gdk::RGBA) -> f32 {
    let shown = mix(fill, text, text.alpha());
    let (a, b) = (luminance(&shown), luminance(fill));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Luminância relativa da WCAG.
fn luminance(color: &gdk::RGBA) -> f32 {
    let [r, g, b] = [color.red(), color.green(), color.blue()].map(|channel| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct KeyboardPreview {
        pub layout: OnceCell<Layout>,
        pub scene: RefCell<Option<Box<dyn Scene>>>,
        /// Quadro já calculado de uma cena parada.
        pub frame: RefCell<Option<Frame>>,
        /// Mostra os quadros da reação ao áudio, que chegam de fora.
        pub live: Cell<bool>,
        pub tick: RefCell<Option<gtk::TickCallbackId>>,
        /// Início da animação, no relógio de quadros, em microssegundos.
        pub start: Cell<Option<i64>>,
        pub elapsed: Cell<Duration>,
        pub handlers: RefCell<Vec<(glib::Object, glib::SignalHandlerId)>>,
        /// O GTK não deixa ler a descrição de volta.
        #[cfg(test)]
        pub descriptions: RefCell<Vec<String>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for KeyboardPreview {
        const NAME: &'static str = "Gf75KeyboardPreview";
        type Type = super::KeyboardPreview;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("keyboard-preview");
            klass.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for KeyboardPreview {
        fn constructed(&self) {
            self.parent_constructed();
            let widget = self.obj();
            let _ = self.layout.set(Layout::f75());
            widget.update_property(&[gtk::accessible::Property::Label(tr("Keyboard Preview"))]);
            widget.describe(None);
            let mut handlers = self.handlers.borrow_mut();

            let style = adw::StyleManager::default();
            let weak = widget.downgrade();
            let redraw = move || {
                if let Some(widget) = weak.upgrade() {
                    widget.queue_draw();
                }
            };
            let again = redraw.clone();
            handlers.push((
                style.clone().upcast(),
                style.connect_dark_notify(move |_| redraw()),
            ));
            handlers.push((
                style.clone().upcast(),
                style.connect_high_contrast_notify(move |_| again()),
            ));

            if let Some(settings) = gtk::Settings::default() {
                let weak = widget.downgrade();
                handlers.push((
                    settings.clone().upcast(),
                    settings.connect_gtk_enable_animations_notify(move |_| {
                        if let Some(widget) = weak.upgrade() {
                            widget.update_animation();
                        }
                    }),
                ));
            }
        }

        fn dispose(&self) {
            if let Some(tick) = self.tick.take() {
                tick.remove();
            }
            for (object, handler) in self.handlers.take() {
                object.disconnect(handler);
            }
        }
    }

    impl WidgetImpl for KeyboardPreview {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let (width, height) = self.obj().total_size();
            let aspect = height / width;
            match orientation {
                gtk::Orientation::Horizontal => (MIN_WIDTH, NATURAL_WIDTH, -1, -1),
                // Com a largura conhecida, a altura é sempre a proporcional: a
                // página rolável dá aos filhos só a altura mínima.
                _ if for_size >= 0 => {
                    let height = (for_size.max(MIN_WIDTH) as f32 * aspect).ceil() as i32;
                    (height, height, -1, -1)
                }
                _ => {
                    let minimum = (MIN_WIDTH as f32 * aspect).ceil() as i32;
                    let natural = (NATURAL_WIDTH as f32 * aspect).ceil() as i32;
                    (minimum, natural, -1, -1)
                }
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }
    }
}

glib::wrapper! {
    pub struct KeyboardPreview(ObjectSubclass<imp::KeyboardPreview>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for KeyboardPreview {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl KeyboardPreview {
    /// Troca o que é mostrado. Uma cena parada é calculada uma vez só.
    pub fn set_scene(&self, scene: impl Scene + 'static) {
        let imp = self.imp();
        let frame = (!scene.is_animated()).then(|| scene.frame(self.layout(), Duration::ZERO));
        imp.live.set(false);
        self.describe(frame.as_ref());
        imp.frame.replace(frame);
        imp.scene.replace(Some(Box::new(scene)));
        imp.start.set(None);
        imp.elapsed.set(Duration::ZERO);
        self.update_animation();
        self.queue_draw();
    }

    /// Mostra um quadro da reação ao áudio. A descrição fica a mesma até a próxima
    /// cena, para o leitor de tela não receber uma mudança a cada quadro.
    pub fn show_live(&self, frame: Frame) {
        let imp = self.imp();
        if !imp.live.replace(true) {
            imp.scene.replace(None);
            self.update_animation();
            self.set_description(tr("Reacting to the audio"));
        }
        imp.frame.replace(Some(frame));
        self.queue_draw();
    }

    pub fn layout(&self) -> &Layout {
        self.imp().layout.get().expect("definido em constructed")
    }

    /// Se há uma animação em andamento.
    pub fn is_animating(&self) -> bool {
        self.imp().tick.borrow().is_some()
    }

    /// Liga a animação só para uma cena animada e se o sistema permitir.
    fn update_animation(&self) {
        let imp = self.imp();
        let animated = imp
            .scene
            .borrow()
            .as_ref()
            .is_some_and(|scene| scene.is_animated());
        let allowed =
            gtk::Settings::default().is_none_or(|settings| settings.is_gtk_enable_animations());
        let wanted = animated && allowed;
        if wanted == self.is_animating() {
            return;
        }
        if wanted {
            let tick = self.add_tick_callback(|widget, clock| {
                let imp = widget.imp();
                let now = clock.frame_time();
                let start = *imp.start.get().get_or_insert(now);
                imp.start.set(Some(start));
                imp.elapsed
                    .set(Duration::from_micros((now - start).max(0) as u64));
                widget.queue_draw();
                glib::ControlFlow::Continue
            });
            imp.tick.replace(Some(tick));
        } else {
            if let Some(tick) = imp.tick.take() {
                tick.remove();
            }
            // Parada, a cena mostra o primeiro quadro.
            imp.start.set(None);
            imp.elapsed.set(Duration::ZERO);
            self.queue_draw();
        }
    }

    /// Quadro a desenhar agora.
    pub(crate) fn current_frame(&self) -> Option<Frame> {
        let imp = self.imp();
        if let Some(frame) = imp.frame.borrow().as_ref() {
            return Some(frame.clone());
        }
        let scene = imp.scene.borrow();
        Some(scene.as_ref()?.frame(self.layout(), imp.elapsed.get()))
    }

    /// Largura e altura do gabinete, em u.
    fn total_size(&self) -> (f32, f32) {
        let case = self.layout().case;
        (
            case.width + 2.0 * case.padding,
            case.height + 2.0 * case.padding,
        )
    }

    /// Descrição para leitores de tela.
    fn describe(&self, frame: Option<&Frame>) {
        let text = frame.map_or_else(|| tr("Lighting not known yet").to_owned(), describe_frame);
        self.set_description(&text);
    }

    fn set_description(&self, text: &str) {
        self.update_property(&[gtk::accessible::Property::Description(text)]);
        #[cfg(test)]
        self.imp().descriptions.borrow_mut().push(text.to_owned());
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let layout = self.layout();
        let (total_width, total_height) = self.total_size();
        let (width, height) = (self.width() as f32, self.height() as f32);
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        // Mantém a proporção e centraliza.
        let unit = (width / total_width).min(height / total_height);
        let origin = graphene::Point::new(
            (width - total_width * unit) / 2.0,
            (height - total_height * unit) / 2.0,
        );
        let ink = self.color();
        let high_contrast = adw::StyleManager::default().is_high_contrast();
        let palette = Palette::new(&ink, high_contrast);
        let frame = self.current_frame();
        let leds: Vec<Led> = match &frame {
            Some(frame) if frame.accuracy != Accuracy::Unknown => frame.leds.clone(),
            _ => vec![Led::OFF; layout.keys.len()],
        };

        snapshot.save();
        snapshot.translate(&origin);
        let case = layout.case;
        let body = rounded(
            graphene::Rect::new(0.0, 0.0, total_width * unit, total_height * unit),
            case.radius * unit,
        );
        snapshot.push_rounded_clip(&body);
        snapshot.append_color(&palette.case, body.bounds());
        snapshot.pop();
        border(
            snapshot,
            &body,
            &palette.case_edge,
            if high_contrast { 2.0 } else { 1.0 },
        );

        snapshot.translate(&graphene::Point::new(
            case.padding * unit,
            case.padding * unit,
        ));
        let caps: Vec<gsk::RoundedRect> = layout
            .keys
            .iter()
            .map(|key| {
                let gap = KEY_GAP * unit / 2.0;
                rounded(
                    graphene::Rect::new(
                        key.rect.x * unit + gap,
                        key.rect.y * unit + gap,
                        key.rect.width * unit - 2.0 * gap,
                        key.rect.height * unit - 2.0 * gap,
                    ),
                    KEY_RADIUS * unit,
                )
            })
            .collect();

        // Primeiro o brilho, que fica por baixo das teclas.
        for (cap, led) in caps.iter().zip(&leds) {
            if led.is_lit() {
                let glow = rgba(led.color, intensity(led.level) * palette.glow);
                snapshot.append_outset_shadow(
                    cap,
                    &glow,
                    0.0,
                    0.0,
                    GLOW_SPREAD * unit,
                    GLOW_RADIUS * unit,
                );
            }
        }

        let legends = legends_fit(unit);
        for ((cap, led), key) in caps.iter().zip(&leds).zip(&layout.keys) {
            let fill = palette.cap(led);
            snapshot.push_rounded_clip(cap);
            snapshot.append_color(&fill, cap.bounds());
            snapshot.pop();
            border(
                snapshot,
                cap,
                &palette.key_edge,
                if high_contrast { 1.5 } else { 1.0 },
            );

            if legends && !key.label.is_empty() {
                let color = legend_color(&ink, &fill);
                self.legend(snapshot, cap.bounds(), &key.label, unit, &color);
            }
        }

        for knob in &layout.knobs {
            let size = knob.diameter * unit;
            let bounds = graphene::Rect::new(
                knob.x * unit - size / 2.0,
                knob.y * unit - size / 2.0,
                size,
                size,
            );
            let outline = rounded(bounds, size / 2.0);
            snapshot.push_rounded_clip(&outline);
            // Metal escovado: um pouco mais claro em cima.
            snapshot.append_linear_gradient(
                &bounds,
                &graphene::Point::new(bounds.x(), bounds.y()),
                &graphene::Point::new(bounds.x(), bounds.y() + size),
                &[
                    gsk::ColorStop::new(0.0, mix(&palette.knob, &palette.shine, 0.25)),
                    gsk::ColorStop::new(1.0, palette.knob),
                ],
            );
            snapshot.pop();
            border(
                snapshot,
                &outline,
                &palette.knob_edge,
                if high_contrast { 2.0 } else { 1.0 },
            );
        }
        snapshot.restore();
    }

    fn legend(
        &self,
        snapshot: &gtk::Snapshot,
        cap: &graphene::Rect,
        text: &str,
        unit: f32,
        color: &gdk::RGBA,
    ) {
        let inset = LEGEND_INSET * unit;
        snapshot.save();
        snapshot.translate(&graphene::Point::new(cap.x() + inset, cap.y() + inset));
        snapshot.append_layout(&self.legend_layout(cap.width(), text, unit), color);
        snapshot.restore();
    }

    fn legend_layout(&self, cap_width: f32, text: &str, unit: f32) -> pango::Layout {
        let width = (cap_width - LEGEND_INSET * unit).max(0.0);
        let layout = self.create_pango_layout(Some(text));
        layout.set_width((width * pango::SCALE as f32) as i32);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        let mut font = layout.context().font_description().unwrap_or_default();
        let size = legend_size(unit);
        font.set_absolute_size(size * f64::from(pango::SCALE));
        layout.set_font_description(Some(&font));
        // Em algumas fontes, PgUp e PgDn passam um pouco da tecla.
        if layout.is_ellipsized() {
            font.set_absolute_size((size - 1.0) * f64::from(pango::SCALE));
            layout.set_font_description(Some(&font));
        }
        layout
    }
}

/// Brilho percebido: o olho distingue melhor os níveis baixos.
fn intensity(level: f32) -> f32 {
    level.clamp(0.0, 1.0).powf(0.6)
}

fn rgba(color: Rgb, alpha: f32) -> gdk::RGBA {
    let [r, g, b] = [color.r, color.g, color.b].map(|channel| f32::from(channel) / 255.0);
    gdk::RGBA::new(r, g, b, alpha.clamp(0.0, 1.0))
}

/// Se as legendas ficam legíveis com teclas de `unit` pixels.
fn legends_fit(unit: f32) -> bool {
    let settings = gtk::Settings::default();
    let minimum = adw::LengthUnit::Sp.to_px(MIN_LEGEND, settings.as_ref());
    legend_size(unit) >= minimum
}

/// Tamanho das legendas em pixels inteiros: com frações, o ajuste da fonte à grade corta o
/// topo das letras.
fn legend_size(unit: f32) -> f64 {
    f64::from(LEGEND_SIZE * unit).floor()
}

/// Mistura `amount` de `other` em `base`, mantendo a transparência de `base`.
fn mix(base: &gdk::RGBA, other: &gdk::RGBA, amount: f32) -> gdk::RGBA {
    let amount = amount.clamp(0.0, 1.0);
    let blend = |a: f32, b: f32| a + (b - a) * amount;
    gdk::RGBA::new(
        blend(base.red(), other.red()),
        blend(base.green(), other.green()),
        blend(base.blue(), other.blue()),
        base.alpha(),
    )
}

fn rounded(bounds: graphene::Rect, radius: f32) -> gsk::RoundedRect {
    gsk::RoundedRect::from_rect(bounds, radius.max(0.0))
}

fn border(snapshot: &gtk::Snapshot, outline: &gsk::RoundedRect, color: &gdk::RGBA, width: f32) {
    snapshot.append_border(outline, &[width; 4], &[*color; 4]);
}

/// Texto para leitores de tela, como "Todas as teclas em azul, brilho 100%".
fn describe_frame(frame: &Frame) -> String {
    if frame.accuracy == Accuracy::Unknown {
        return tr("The keyboard is in a mode GF75 does not show").to_owned();
    }
    let lit: Vec<&Led> = frame.leds.iter().filter(|led| led.is_lit()).collect();
    let Some(first) = lit.first() else {
        return tr("Lighting off").to_owned();
    };
    let percent = (lit.iter().map(|led| led.level).fold(0.0, f32::max) * 100.0).round();
    let same = lit.iter().all(|led| led.color == first.color);
    let still = frame.accuracy == Accuracy::Approximate;
    let color = crate::color_section::describe_color(first.color);
    let values = [("color", color.as_str()), ("percent", &percent.to_string())];
    match (same, still) {
        (true, false) => tr_with("All keys in {color}, brightness {percent}%", &values),
        (true, true) => tr_with(
            "All keys in {color}, brightness {percent}%. The effect is shown still.",
            &values,
        ),
        (false, false) => tr_with("Keys in many colors, brightness {percent}%", &values),
        (false, true) => tr_with(
            "Keys in many colors, brightness {percent}%. The effect is shown still.",
            &values,
        ),
    }
}

#[cfg(test)]
pub mod tests {
    use std::rc::Rc;

    use gf75_core::{Effect, Lighting, Mode, Settings, StaticScene};

    use super::*;

    const BLUE: Rgb = Rgb::new(0x35, 0x84, 0xe4);

    pub fn lighting(mode: Mode, color: Option<Rgb>, brightness: u8) -> Lighting {
        Lighting {
            mode,
            color,
            brightness,
            custom_slot: BLUE,
            effects: [Settings {
                color: None,
                brightness: 9,
                speed: 2,
            }; 17],
        }
    }

    #[test]
    fn brilho_percebido_cresce_sem_passar_do_maximo() {
        assert_eq!(intensity(0.0), 0.0);
        assert_eq!(intensity(1.0), 1.0);
        assert_eq!(intensity(2.0), 1.0);
        assert!(
            intensity(1.0 / 9.0) > 1.0 / 9.0,
            "níveis baixos aparecem mais"
        );
        let levels: Vec<f32> = (0..=9).map(|level| intensity(level as f32 / 9.0)).collect();
        assert!(levels.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn mistura_mantem_a_transparencia() {
        let base = gdk::RGBA::new(0.0, 0.0, 0.0, 0.5);
        let white = gdk::RGBA::new(1.0, 1.0, 1.0, 1.0);
        let half = mix(&base, &white, 0.5);
        assert_eq!((half.red(), half.alpha()), (0.5, 0.5));
        assert_eq!(mix(&base, &white, 3.0).red(), 1.0);
    }

    /// Cores de texto da libadwaita nos temas escuro e claro e em alto contraste, e
    /// a do tema claro do Ubuntu.
    const INKS: [gdk::RGBA; 4] = [
        gdk::RGBA::new(0.24, 0.24, 0.24, 1.0),
        gdk::RGBA::WHITE,
        gdk::RGBA::new(0.0, 0.0, 6.0 / 255.0, 0.8),
        gdk::RGBA::BLACK,
    ];

    #[test]
    fn calcula_o_contraste_da_wcag() {
        let near = |value: f32, expected: f32| (value - expected).abs() < 0.01;
        assert!(near(contrast(&gdk::RGBA::BLACK, &gdk::RGBA::WHITE), 21.0));
        // O exemplo conhecido do cinza #767676 sobre branco.
        let gray = rgba(Rgb::new(0x76, 0x76, 0x76), 1.0);
        assert!(near(contrast(&gray, &gdk::RGBA::WHITE), 4.54));
        // Um texto transparente some no fundo.
        let clear = gdk::RGBA::BLACK.with_alpha(0.0);
        assert!(near(contrast(&clear, &gdk::RGBA::WHITE), 1.0));
    }

    #[test]
    fn legendas_contrastam_com_todas_as_cores() {
        let colors = crate::color_section::PRESETS.map(|(_, color)| color);
        for ink in INKS {
            for high_contrast in [false, true] {
                let palette = Palette::new(&ink, high_contrast);
                for color in colors.into_iter().chain([BLUE]) {
                    for level in 0..=9 {
                        let level = level as f32 / 9.0;
                        let fill = palette.cap(&Led { color, level });
                        let value = contrast(&legend_color(&ink, &fill), &fill);
                        assert!(value >= MIN_CONTRAST, "{color} a {level}: {value}");
                    }
                }
            }
        }
    }

    /// Nos dois temas, e a do gabinete inclusive contra o fundo da página.
    #[test]
    fn bordas_aparecem_em_alto_contraste() {
        for ink in INKS {
            let palette = Palette::new(&ink, true);
            let page = if luminance(&ink) > 0.5 {
                rgba(Rgb::new(0x24, 0x24, 0x24), 1.0)
            } else {
                gdk::RGBA::WHITE
            };
            for (edge, inside) in [
                (palette.case_edge, palette.case),
                (palette.key_edge, palette.key),
                (palette.knob_edge, palette.knob),
            ] {
                let value = contrast(&edge, &inside);
                assert!(value >= 3.0, "{value}");
            }
            let shown = mix(&palette.case, &palette.case_edge, 0.5);
            assert!(contrast(&shown, &page) >= 3.0);
        }
    }

    /// Cena que muda com o tempo, só para conferir a animação.
    struct Blink(Rc<Cell<u32>>);

    impl Scene for Blink {
        fn frame(&self, layout: &Layout, time: Duration) -> Frame {
            self.0.set(self.0.get() + 1);
            let mut frame = Frame::off(layout, Accuracy::Approximate);
            if time.as_millis() % 1000 < 500 {
                frame.leds.fill(Led {
                    color: BLUE,
                    level: 1.0,
                });
            }
            frame
        }

        fn is_animated(&self) -> bool {
            true
        }
    }

    fn description(widget: &KeyboardPreview) -> String {
        let descriptions = widget.imp().descriptions.borrow();
        descriptions.last().cloned().unwrap_or_default()
    }

    /// Chamado pelo teste com sessão gráfica, em `window`.
    pub fn check_preview() {
        let widget = KeyboardPreview::default();
        assert_eq!(widget.accessible_role(), gtk::AccessibleRole::Img);
        assert!(widget.current_frame().is_none());

        // As legendas somem antes de ficarem ilegíveis, e antes com texto ampliado.
        let settings = gtk::Settings::default().unwrap();
        let normal = settings.gtk_xft_dpi();
        assert!(legends_fit(27.0) && !legends_fit(20.0));
        settings.set_gtk_xft_dpi(normal * 3 / 2);
        assert!(!legends_fit(27.0) && legends_fit(40.0));
        settings.set_gtk_xft_dpi(normal);

        // Em pixels inteiros, elas saem sem cortes e cabem nas teclas.
        for unit in 25..=60 {
            let unit = unit as f32;
            for key in &widget.layout().keys {
                let width = (key.rect.width - KEY_GAP) * unit;
                let layout = widget.legend_layout(width, &key.label, unit);
                let size = layout.font_description().unwrap().size();
                assert_eq!(size % pango::SCALE, 0, "tamanho da legenda a {unit}");
                assert!(!layout.is_ellipsized(), "{} cortada a {unit}", key.label);
            }
        }

        // Mantém a proporção do gabinete.
        let (width, height) = widget.total_size();
        let (minimum, natural, _, _) = widget.measure(gtk::Orientation::Vertical, 800);
        assert_eq!(natural, (800.0 * height / width).ceil() as i32);
        assert_eq!(minimum, natural, "na página rolável vale a mínima");
        let (minimum, natural, _, _) = widget.measure(gtk::Orientation::Vertical, -1);
        assert!(minimum > 0 && minimum < natural);
        assert_eq!(widget.request_mode(), gtk::SizeRequestMode::HeightForWidth);

        // Cena parada: um quadro só, sem animação.
        widget.set_scene(StaticScene::new(lighting(Mode::Fixed, Some(BLUE), 9)));
        assert!(!widget.is_animating());
        assert!(description(&widget).contains(&crate::color_section::describe_color(BLUE)));
        widget.set_scene(StaticScene::new(lighting(
            Mode::Fixed,
            Some(Rgb::new(0xff, 0, 0)),
            9,
        )));
        assert!(description(&widget).contains(&tr("Red").to_lowercase()));
        widget.set_scene(StaticScene::new(lighting(Mode::Off, Some(BLUE), 9)));
        assert_eq!(description(&widget), tr("Lighting off"));
        widget.set_scene(StaticScene::new(lighting(
            Mode::Effect(Effect::new(3).unwrap()),
            None,
            9,
        )));
        assert!(
            description(&widget).starts_with(
                tr("Keys in many colors, brightness {percent}%")
                    .split("{percent}")
                    .next()
                    .unwrap()
            )
        );

        // Durante a reação, a descrição não muda a cada quadro.
        widget.imp().descriptions.borrow_mut().clear();
        for level in [0.2, 0.9, 0.5] {
            let mut frame = Frame::off(&Layout::f75(), Accuracy::Exact);
            frame.leds.fill(Led { color: BLUE, level });
            widget.show_live(frame.clone());
            assert_eq!(widget.current_frame(), Some(frame));
        }
        assert_eq!(
            *widget.imp().descriptions.borrow(),
            [tr("Reacting to the audio")]
        );
        widget.set_scene(StaticScene::new(lighting(Mode::Off, Some(BLUE), 9)));
        assert_eq!(description(&widget), tr("Lighting off"));

        // Cena animada: só com as animações do sistema ligadas.
        let settings = gtk::Settings::default().unwrap();
        let previous = settings.is_gtk_enable_animations();
        let calls = Rc::new(Cell::new(0));
        settings.set_gtk_enable_animations(true);
        widget.set_scene(Blink(calls.clone()));
        let window = gtk::Window::builder()
            .child(&widget)
            .default_width(640)
            .build();
        window.present();
        assert!(widget.is_animating());
        settings.set_gtk_enable_animations(false);
        assert!(!widget.is_animating(), "respeita a preferência do sistema");
        settings.set_gtk_enable_animations(true);
        assert!(widget.is_animating());
        widget.set_scene(StaticScene::new(lighting(Mode::Fixed, Some(BLUE), 9)));
        assert!(!widget.is_animating(), "cena parada desliga a animação");
        settings.set_gtk_enable_animations(previous);
        window.close();
    }
}
