#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Cierre: cuadre de caja con apertura, entradas y salidas por método, cuentas por cobrar y pagar,
//! conteo de billetes y monedas, cierre con diferencia e historial.

mod csvx;
mod dinero;
mod logica;

use comun::{eframe, egui, ic, icono, Aviso, Idioma, Marca, Paleta};
use dinero::Moneda;
use egui::{Align, Color32, CornerRadius, Key, Layout, Margin, RichText, vec2};
use egui_extras::{Column, TableBuilder};
use logica::{Banda, Cierre, Datos, Err as E, EstadoCuenta, Lado, Metodo};

const MARCA: Marca = Marca { nombre: "Cierre", id: "cierre", acento_claro: "#15703a", acento_oscuro: "#4ade80", icono_png: include_bytes!("../assets/icon.png") };
const ARCHIVO: &str = "datos.json";

#[derive(PartialEq, Clone, Copy)]
enum Vista {
    Caja,
    Cuentas,
    Cierre,
    Historial,
    Analisis,
    Ajustes,
}

enum Confirma {
    Copia(Box<Datos>),
    Movs(String),
    Cuentas(String),
    Reabrir(String),
    BorrarMov(u64),
}

struct Abono {
    id: u64,
    monto: String,
    metodo: Metodo,
    en_caja: bool,
}

struct App {
    datos: Datos,
    idioma: Idioma,
    vista: Vista,
    // caja
    base: String,
    entrada: bool,
    monto: String,
    metodo: Metodo,
    categoria: String,
    concepto: String,
    // cuentas
    lado: Lado,
    c_tercero: String,
    c_concepto: String,
    c_monto: String,
    c_venc: String,
    abono: Option<Abono>,
    // cierre
    nota: String,
    detalle: Option<String>,
    confirma: Option<Confirma>,
    aviso: Aviso,
    sucio: bool,
    hoy: String,
}

fn leer_texto(ruta: &std::path::Path) -> std::io::Result<String> {
    let b = std::fs::read(ruta)?;
    // Excel en español guarda en Windows-1252: si no es UTF-8 se lee byte a byte.
    Ok(String::from_utf8(b.clone()).unwrap_or_else(|_| b.iter().map(|&x| x as char).collect()))
}

impl App {
    fn new() -> Self {
        let captura = comun::captura_activa();
        let mut datos: Datos = if captura { Datos::default() } else { comun::cargar(MARCA.id, ARCHIVO) };
        let idioma = if captura { comun::idioma_inicial() } else { datos.idioma.unwrap_or_else(comun::idioma_inicial) };
        let hoy = logica::fecha_str(logica::hoy());
        let mut vista = Vista::Caja;
        let mut detalle = None;
        if captura {
            datos = Datos::ejemplo(idioma);
            match comun::vista_captura().as_deref() {
                Some("cuentas") => vista = Vista::Cuentas,
                Some("cierre") => vista = Vista::Cierre,
                Some("historial") => {
                    vista = Vista::Historial;
                    detalle = datos.cierres.last().map(|c| c.fecha.clone());
                }
                Some("analisis") => vista = Vista::Analisis,
                Some("ajustes") => vista = Vista::Ajustes,
                _ => {}
            }
        }
        let c_venc = logica::fecha_str(logica::hoy() + chrono::Duration::days(30));
        Self {
            datos,
            idioma,
            vista,
            base: String::new(),
            entrada: true,
            monto: String::new(),
            metodo: Metodo::Efectivo,
            categoria: "venta".into(),
            concepto: String::new(),
            lado: Lado::Cobrar,
            c_tercero: String::new(),
            c_concepto: String::new(),
            c_monto: String::new(),
            c_venc,
            abono: None,
            nota: String::new(),
            detalle,
            confirma: None,
            aviso: Aviso::default(),
            sucio: false,
            hoy,
        }
    }

    fn t<'a>(&self, en: &'a str, es: &'a str) -> &'a str {
        self.idioma.t(en, es)
    }
    fn m(&self) -> Moneda {
        self.datos.moneda
    }

    fn err(&self, e: E) -> String {
        let m = self.m();
        match e {
            E::Monto => self.t("Enter an amount greater than zero.", "Escribe un monto mayor que cero.").into(),
            E::SinCategoria => self.t("Pick a category.", "Elige una categoría.").into(),
            E::DiaCerrado => self.t("This day is closed. Reopen it from the history to change it.", "Ese día está cerrado. Reábrelo desde el historial para cambiarlo.").into(),
            E::YaCerrado => self.t("This day is already closed.", "Este día ya está cerrado.").into(),
            E::Tercero => self.t("Enter the name.", "Escribe el nombre.").into(),
            E::Fecha => self.t("Due date must be YYYY-MM-DD.", "El vencimiento debe ser AAAA-MM-DD.").into(),
            E::NoExiste => self.t("That item no longer exists.", "Ese elemento ya no existe.").into(),
            E::Excede { saldo } => format!("{} {}", self.t("More than the balance:", "Más que el saldo:"), m.fmt(saldo)),
        }
    }

    fn fallo(&mut self, e: E) {
        let m = self.err(e);
        self.aviso.error(m);
    }

    fn ok(&mut self, en: &str, es: &str) {
        let m = self.t(en, es).to_string();
        self.aviso.ok(m);
        self.sucio = true;
    }

    fn registrar(&mut self) {
        let Some(monto) = self.m().parse(&self.monto) else { return self.fallo(E::Monto) };
        let (e, me, ca, co) = (self.entrada, self.metodo, self.categoria.clone(), self.concepto.clone());
        match self.datos.registrar(e, monto, me, &ca, &co, logica::ahora()) {
            Ok(_) => {
                self.monto.clear();
                self.concepto.clear();
                self.ok("Movement recorded.", "Movimiento registrado.");
            }
            Err(x) => self.fallo(x),
        }
    }

    fn exportar(&mut self, nombre: &str, filtro: &str, contenido: String) {
        let Some(ruta) = rfd::FileDialog::new().add_filter(filtro, &[filtro.to_lowercase().as_str()]).set_file_name(nombre).save_file() else { return };
        match std::fs::write(&ruta, contenido) {
            Ok(()) => {
                let m = format!("{} {}", self.t("Saved to", "Guardado en"), ruta.display());
                self.aviso.ok(m)
            }
            Err(e) => {
                let m = format!("{}: {e}", self.t("Could not save", "No se pudo guardar"));
                self.aviso.error(m)
            }
        }
    }

    fn leer_archivo(&mut self, ruta: Option<std::path::PathBuf>, filtro: &str, exts: &[&str]) -> Option<String> {
        let ruta = ruta.or_else(|| rfd::FileDialog::new().add_filter(filtro, exts).pick_file())?;
        match leer_texto(&ruta) {
            Ok(s) => Some(s),
            Err(e) => {
                let m = format!("{}: {e}", self.t("Could not read the file", "No se pudo leer el archivo"));
                self.aviso.error(m);
                None
            }
        }
    }

    fn importar_csv(&mut self, ruta: Option<std::path::PathBuf>, cuentas: bool) {
        if let Some(s) = self.leer_archivo(ruta, "CSV", &["csv", "txt"]) {
            self.confirma = Some(if cuentas { Confirma::Cuentas(s) } else { Confirma::Movs(s) });
        }
    }

    fn importar_copia(&mut self) {
        let Some(s) = self.leer_archivo(None, "JSON", &["json"]) else { return };
        match serde_json::from_str::<Datos>(&s) {
            Ok(d) => self.confirma = Some(Confirma::Copia(Box::new(d))),
            Err(e) => {
                let m = format!("{}: {e}", self.t("That file is not a valid backup", "Ese archivo no es una copia válida"));
                self.aviso.error(m)
            }
        }
    }

    // ---- Piezas ----

    fn chip(&self, ui: &mut egui::Ui, texto: &str, c: Color32) {
        egui::Frame::new().fill(c.gamma_multiply(0.16)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(texto).small().strong().color(c)).selectable(false));
        });
    }

    fn tarjeta_cifra(ui: &mut egui::Ui, p: &Paleta, titulo: &str, valor: &str, color: Option<Color32>, nota: &str) {
        comun::tarjeta(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(titulo).small().color(p.texto2)).truncate());
            ui.add(egui::Label::new(RichText::new(valor).size(22.0).strong().color(color.unwrap_or(p.texto))).truncate());
            ui.add(egui::Label::new(RichText::new(nota).small().color(p.texto2)).truncate());
        });
    }

    fn fila_cifras(&self, ui: &mut egui::Ui, items: &[(String, String, Option<Color32>, String)], p: &Paleta) {
        let ancho = ui.available_width();
        let cols = ((ancho + 12.0) / 220.0).floor().clamp(1.0, items.len() as f32) as usize;
        for fila in items.chunks(cols) {
            ui.columns(cols, |c| {
                for (i, (t, v, col, n)) in fila.iter().enumerate() {
                    Self::tarjeta_cifra(&mut c[i], p, t, v, *col, n);
                }
            });
        }
    }

    fn barra(&mut self, ui: &mut egui::Ui, p: &Paleta) {
        egui::Panel::top("barra").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(MARCA.nombre).heading().color(p.acento));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.idioma.selector(ui) {
                        self.datos.idioma = Some(self.idioma);
                        self.sucio = true;
                    }
                    let tip = self.t("Settings and data", "Ajustes y datos");
                    if ui.selectable_label(self.vista == Vista::Ajustes, icono(ic::AJUSTES, 18.0)).on_hover_text(tip).clicked() {
                        self.vista = Vista::Ajustes;
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                let items = [
                    (Vista::Caja, self.t("Register", "Caja")),
                    (Vista::Cuentas, self.t("Accounts", "Cuentas")),
                    (Vista::Cierre, self.t("Count & close", "Conteo y cierre")),
                    (Vista::Historial, self.t("History", "Historial")),
                    (Vista::Analisis, self.t("Analysis", "Análisis")),
                ];
                for (v, n) in items {
                    if ui.selectable_label(self.vista == v, n).clicked() {
                        self.vista = v;
                    }
                }
            });
        });
    }

    fn cerrado_aviso(&self, ui: &mut egui::Ui, p: &Paleta) {
        if let Some(c) = self.datos.cierre(&self.hoy) {
            let (txt, col) = self.texto_dif(c.diferencia, p);
            comun::tarjeta(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(icono(ic::CANDADO, 16.0).color(p.texto2));
                    ui.label(format!("{} {} · ", self.t("Today is closed at", "Hoy está cerrado a las"), c.hora));
                    ui.label(RichText::new(txt).strong().color(col));
                });
            });
        }
    }

    fn texto_dif(&self, d: i64, p: &Paleta) -> (String, Color32) {
        let m = self.m();
        match d {
            0 => (self.t("Balanced", "Cuadrado").into(), p.exito),
            d if d > 0 => (format!("{} {}", self.t("Surplus", "Sobrante"), m.fmt(d)), p.aviso),
            d => (format!("{} {}", self.t("Shortage", "Faltante"), m.fmt(-d)), p.peligro),
        }
    }

    // ---- Vistas ----

    fn caja(&mut self, ui: &mut egui::Ui, p: &Paleta) {
        let m = self.m();
        let idioma = self.idioma;
        let hoy = self.hoy.clone();
        let cerrado = self.datos.cierre(&hoy).is_some();
        let saldo = self.datos.saldo(&hoy);
        let dia = logica::hoy().format("%d").to_string().parse::<u32>().unwrap_or(1);
        let baja = self.datos.alerta_baja(saldo);
        let items = vec![
            (self.t("Balance today", "Saldo de hoy").to_string(), m.fmt(saldo), Some(if baja { p.peligro } else { p.texto }), format!("{} {}", self.t("In", "Entradas"), m.fmt(self.datos.entradas(&hoy)))),
            (self.t("Projected (30 days)", "Proyectado (30 días)").to_string(), m.fmt(logica::proyectado(saldo, dia)), None, self.t("Balance / day of month x 30", "Saldo / día del mes x 30").to_string()),
            (self.t("Alert", "Alerta").to_string(), if baja { self.t("LOW", "BAJO") } else { self.t("OK", "OK") }.to_string(), Some(if baja { p.peligro } else { p.exito }), format!("{} {}", self.t("Below", "Bajo"), m.fmt(self.datos.config.alerta_sobregiro))),
            (self.t("Cash expected", "Efectivo esperado").to_string(), m.fmt(self.datos.esperado_efectivo(&hoy)), None, format!("{} {}", self.t("Out", "Salidas"), m.fmt(self.datos.salidas(&hoy)))),
        ];
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            self.cerrado_aviso(ui, p);
            // Apertura
            comun::tarjeta(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(idioma.t("Opening float (cash at the start of the day)", "Apertura (efectivo con que empieza el día)")).strong());
                match self.datos.apertura(&hoy) {
                    Some(b) if self.base.is_empty() => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(m.fmt(b)).size(18.0).strong());
                            if !cerrado && ui.button(idioma.t("Change", "Cambiar")).clicked() {
                                self.base = m.plano(b);
                            }
                        });
                    }
                    _ => {
                        ui.horizontal(|ui| {
                            let r = ui.add(egui::TextEdit::singleline(&mut self.base).hint_text(m.fmt(0)).desired_width(140.0));
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            let etiqueta = idioma.t("Open the day", "Abrir el día");
                            let b = if self.datos.apertura(&hoy).is_none() { comun::boton_primario(ui, etiqueta) } else { ui.button(idioma.t("Save", "Guardar")) };
                            if b.clicked() || enter {
                                match m.parse(&self.base) {
                                    Some(v) => match self.datos.abrir(&hoy, v) {
                                        Ok(()) => {
                                            self.base.clear();
                                            self.ok("Opening float saved.", "Apertura guardada.");
                                        }
                                        Err(x) => self.fallo(x),
                                    },
                                    None => self.fallo(E::Monto),
                                }
                            }
                        });
                    }
                }
            });
            ui.add_space(8.0);
            self.fila_cifras(ui, &items, p);
            ui.add_space(8.0);
            let ancho = ui.available_width();
            let form = |this: &mut Self, ui: &mut egui::Ui| {
                comun::tarjeta(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(this.t("Quick entry", "Registro rápido")).strong());
                    ui.horizontal(|ui| {
                        let (a, b) = (this.t("In  +", "Entrada +"), this.t("Out  -", "Salida -"));
                        if ui.selectable_value(&mut this.entrada, true, a).clicked() {
                            this.categoria = "venta".into();
                        }
                        if ui.selectable_value(&mut this.entrada, false, b).clicked() {
                            this.categoria = "inventario".into();
                        }
                    });
                    ui.label(RichText::new(format!("{} ({})", this.t("Amount", "Monto"), m.codigo())).small().color(p.texto2));
                    let r = ui.add(egui::TextEdit::singleline(&mut this.monto).id_salt("monto").desired_width(f32::INFINITY));
                    let mut enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.label(RichText::new(this.t("Method", "Método")).small().color(p.texto2));
                    ui.horizontal_wrapped(|ui| {
                        for mt in Metodo::TODOS {
                            ui.selectable_value(&mut this.metodo, mt, mt.nombre(idioma));
                        }
                    });
                    ui.label(RichText::new(this.t("Category", "Categoría")).small().color(p.texto2));
                    let cats: &[&str] = if this.entrada { &logica::CATEGORIAS_ENTRADA } else { &logica::CATEGORIAS_SALIDA };
                    if !cats.contains(&this.categoria.as_str()) {
                        this.categoria = cats[0].into();
                    }
                    egui::ComboBox::from_id_salt("cat").selected_text(logica::categoria_nombre(&this.categoria, idioma)).width(220.0).show_ui(ui, |ui| {
                        for c in cats {
                            ui.selectable_value(&mut this.categoria, c.to_string(), logica::categoria_nombre(c, idioma));
                        }
                    });
                    ui.label(RichText::new(this.t("Concept (optional)", "Concepto (opcional)")).small().color(p.texto2));
                    let r2 = ui.add(egui::TextEdit::singleline(&mut this.concepto).desired_width(f32::INFINITY));
                    enter |= r2.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if comun::boton_primario(ui, this.t("Record", "Registrar")).clicked() || enter {
                        this.registrar();
                    }
                });
            };
            let lista = |this: &mut Self, ui: &mut egui::Ui| {
                comun::tarjeta(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(this.t("By method today", "Por método hoy")).strong());
                    for (mt, e, s) in this.datos.por_metodo(&hoy) {
                        if e == 0 && s == 0 {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            ui.label(mt.nombre(idioma));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(m.fmt(e - s)).strong());
                                ui.label(RichText::new(format!("+{} / -{}", m.fmt(e), m.fmt(s))).small().color(p.texto2));
                            });
                        });
                    }
                    ui.separator();
                    ui.label(RichText::new(this.t("Movements today", "Movimientos de hoy")).strong());
                    let movs: Vec<logica::Mov> = this.datos.movimientos.iter().rev().filter(|x| x.fecha == hoy).cloned().collect();
                    if movs.is_empty() {
                        ui.label(RichText::new(this.t("No movements today.", "Sin movimientos hoy.")).color(p.texto2));
                    }
                    let mut borrar = None;
                    for mv in &movs {
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if !cerrado && ui.small_button(icono(ic::PAPELERA, 13.0)).on_hover_text(idioma.t("Delete", "Eliminar")).clicked() {
                                    borrar = Some(mv.id);
                                }
                                let col = if mv.monto > 0 { p.exito } else { p.peligro };
                                ui.label(RichText::new(format!("{}{}", if mv.monto > 0 { "+" } else { "" }, m.fmt(mv.monto))).strong().color(col));
                                let extra = if mv.concepto.is_empty() { String::new() } else { format!(" · {}", mv.concepto) };
                                let txt = format!("{} · {} · {}{}", mv.hora, mv.metodo.nombre(idioma), logica::categoria_nombre(&mv.categoria, idioma), extra);
                                ui.add(egui::Label::new(RichText::new(txt).small().color(p.texto2)).truncate());
                            });
                        });
                    }
                    if let Some(id) = borrar {
                        this.confirma = Some(Confirma::BorrarMov(id));
                    }
                });
            };
            if ancho >= 760.0 {
                ui.columns(2, |c| {
                    form(self, &mut c[0]);
                    lista(self, &mut c[1]);
                });
            } else {
                form(self, ui);
                ui.add_space(8.0);
                lista(self, ui);
            }
        });
    }

    fn cuentas(&mut self, ui: &mut egui::Ui, p: &Paleta) {
        let m = self.m();
        let idioma = self.idioma;
        let hoy = logica::hoy();
        let totales = vec![
            (self.t("Receivable total", "Por cobrar").to_string(), m.fmt(self.datos.total_pendiente(Lado::Cobrar)), Some(p.exito), String::new()),
            (self.t("Payable total", "Por pagar").to_string(), m.fmt(self.datos.total_pendiente(Lado::Pagar)), Some(p.peligro), String::new()),
        ];
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            self.fila_cifras(ui, &totales, p);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.lado, Lado::Cobrar, idioma.t("Receivable", "Por cobrar"));
                ui.selectable_value(&mut self.lado, Lado::Pagar, idioma.t("Payable", "Por pagar"));
            });
            comun::tarjeta(ui, |ui| {
                ui.set_width(ui.available_width());
                let (ti, tp) = if self.lado == Lado::Cobrar { (idioma.t("New receivable", "Nueva cuenta por cobrar"), idioma.t("Customer", "Cliente")) } else { (idioma.t("New payable", "Nueva cuenta por pagar"), idioma.t("Supplier", "Proveedor")) };
                ui.label(RichText::new(ti).strong());
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.c_tercero).hint_text(tp).desired_width(150.0));
                    ui.add(egui::TextEdit::singleline(&mut self.c_concepto).hint_text(idioma.t("Concept", "Concepto")).desired_width(150.0));
                    ui.add(egui::TextEdit::singleline(&mut self.c_monto).hint_text(format!("{} ({})", idioma.t("Amount", "Monto"), m.codigo())).desired_width(130.0));
                    ui.add(egui::TextEdit::singleline(&mut self.c_venc).hint_text("YYYY-MM-DD").desired_width(116.0));
                    if ui.button(idioma.t("Add", "Agregar")).clicked() {
                        match m.parse(&self.c_monto) {
                            None => self.fallo(E::Monto),
                            Some(v) => match self.datos.nueva_cuenta(self.lado, &self.c_tercero.clone(), &self.c_concepto.clone(), v, &self.c_venc.clone(), hoy) {
                                Ok(_) => {
                                    self.c_tercero.clear();
                                    self.c_concepto.clear();
                                    self.c_monto.clear();
                                    self.ok("Account saved.", "Cuenta guardada.");
                                }
                                Err(x) => self.fallo(x),
                            },
                        }
                    }
                });
            });
            ui.add_space(8.0);
            let lista: Vec<logica::Cuenta> = self.datos.pendientes(self.lado).into_iter().cloned().collect();
            if lista.is_empty() {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(idioma.t("Nothing pending here.", "Nada pendiente aquí.")).color(p.texto2)));
            }
            for c in &lista {
                let est = self.datos.estado_cuenta(c, hoy);
                comun::tarjeta(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 330.0).max(80.0);
                        ui.allocate_ui_with_layout(vec2(w, 30.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(&c.tercero).strong()).truncate());
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(idioma.t("Pay / collect", "Abonar")).clicked() {
                                self.abono = Some(Abono { id: c.id, monto: m.plano(c.saldo()), metodo: Metodo::Efectivo, en_caja: true });
                            }
                            match est {
                                EstadoCuenta::Vencida => self.chip(ui, idioma.t("Overdue", "Vencida"), p.peligro),
                                EstadoCuenta::Proxima(d) => self.chip(ui, &format!("{d} d"), p.aviso),
                                EstadoCuenta::Normal => {}
                            }
                            ui.label(RichText::new(m.fmt(c.saldo())).strong());
                        });
                    });
                    let abonado = if c.pagado > 0 { format!(" · {} {}", idioma.t("paid", "abonado"), m.fmt(c.pagado)) } else { String::new() };
                    ui.add(egui::Label::new(RichText::new(format!("{} · {} {}{}", c.concepto, idioma.t("due", "vence"), c.vencimiento, abonado)).small().color(p.texto2)).truncate());
                });
                ui.add_space(4.0);
            }
        });
    }

    fn conteo(&mut self, ui: &mut egui::Ui, p: &Paleta) {
        let m = self.m();
        let idioma = self.idioma;
        let hoy = self.hoy.clone();
        let cierre = self.datos.cierre(&hoy).cloned();
        let esperado = self.datos.esperado_efectivo(&hoy);
        let contado = Datos::total_conteo(&self.datos.conteo, m);
        let dif = contado - esperado;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            self.cerrado_aviso(ui, p);
            let ancho = ui.available_width();
            let grid = |this: &mut Self, ui: &mut egui::Ui| {
                comun::tarjeta(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(idioma.t("Count the drawer", "Cuenta el cajón")).strong());
                    let bloqueado = cierre.is_some();
                    for (tipo, titulo) in [('b', idioma.t("Banknotes", "Billetes")), ('m', idioma.t("Coins", "Monedas"))] {
                        ui.label(RichText::new(titulo).small().color(p.texto2));
                        egui::Grid::new(format!("g{tipo}")).num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
                            for (t, v) in logica::denominaciones(m).into_iter().filter(|d| d.0 == tipo) {
                                ui.label(m.fmt(v));
                                let k = logica::clave_denom(t, v);
                                let mut txt = this.datos.conteo.get(&k).filter(|n| **n > 0).map(|n| n.to_string()).unwrap_or_default();
                                let r = ui.add_enabled(!bloqueado, egui::TextEdit::singleline(&mut txt).hint_text("0").desired_width(60.0));
                                if r.changed() {
                                    let n: u32 = txt.trim().parse().unwrap_or(0);
                                    if n == 0 { this.datos.conteo.remove(&k); } else { this.datos.conteo.insert(k.clone(), n); }
                                    this.sucio = true;
                                }
                                let n = this.datos.conteo.get(&k).copied().unwrap_or(0) as i64;
                                ui.label(RichText::new(m.fmt(n * v)).small().color(p.texto2));
                                ui.end_row();
                            }
                        });
                    }
                });
            };
            let resumen = |this: &mut Self, ui: &mut egui::Ui| {
                comun::tarjeta(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(idioma.t("Closing", "Cierre")).strong());
                    let (e, c, d) = match &cierre {
                        Some(x) => (x.esperado, x.contado, x.diferencia),
                        None => (esperado, contado, dif),
                    };
                    let filas = [
                        (idioma.t("Opening float", "Apertura"), this.datos.apertura(&hoy).unwrap_or(0)),
                        (idioma.t("Cash in", "Entradas en efectivo"), this.datos.por_metodo(&hoy)[0].1),
                        (idioma.t("Cash out", "Salidas en efectivo"), -this.datos.por_metodo(&hoy)[0].2),
                        (idioma.t("Expected cash", "Efectivo esperado"), e),
                        (idioma.t("Counted", "Contado"), c),
                    ];
                    for (n, v) in filas {
                        ui.horizontal(|ui| {
                            ui.label(n);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(m.fmt(v)).strong()));
                        });
                    }
                    ui.separator();
                    let (txt, col) = this.texto_dif(d, p);
                    ui.label(RichText::new(txt).size(20.0).strong().color(col));
                    ui.label(RichText::new(idioma.t("Card and transfers are not in the drawer, only cash is counted.", "Tarjeta y transferencias no están en el cajón: solo se cuenta el efectivo.")).small().color(p.texto2));
                    if cierre.is_none() {
                        ui.add(egui::TextEdit::singleline(&mut this.nota).hint_text(idioma.t("Note (optional)", "Nota (opcional)")).desired_width(f32::INFINITY));
                        if comun::boton_primario(ui, idioma.t("Close the day", "Cerrar el día")).clicked() {
                            let (_, h) = logica::ahora();
                            let nota = this.nota.clone();
                            match this.datos.cerrar(&hoy, &h, &nota) {
                                Ok(_) => {
                                    this.nota.clear();
                                    this.ok("Day closed.", "Día cerrado.");
                                }
                                Err(x) => this.fallo(x),
                            }
                        }
                    } else if ui.button(idioma.t("Reopen the day", "Reabrir el día")).clicked() {
                        this.confirma = Some(Confirma::Reabrir(hoy.clone()));
                    }
                });
            };
            if ancho >= 720.0 {
                ui.columns(2, |c| {
                    grid(self, &mut c[0]);
                    resumen(self, &mut c[1]);
                });
            } else {
                resumen(self, ui);
                ui.add_space(8.0);
                grid(self, ui);
            }
        });
    }

    fn historial(&mut self, ui: &mut egui::Ui, p: &Paleta) {
        let m = self.m();
        let idioma = self.idioma;
        if self.datos.cierres.is_empty() {
            let (a, b) = (idioma.t("No closings yet", "Aún no hay cierres").to_string(), idioma.t("Count the drawer and close the day to see it here.", "Cuenta el cajón y cierra el día para verlo aquí.").to_string());
            if comun::vacio(ui, ic::CANDADO, &a, &b, idioma.t("Go to count & close", "Ir a conteo y cierre")) {
                self.vista = Vista::Cierre;
            }
            return;
        }
        ui.horizontal(|ui| {
            if ui.button(idioma.t("Export closings CSV", "Exportar cierres CSV")).clicked() {
                let c = self.datos.cierres_csv(idioma);
                self.exportar("closings.csv", "CSV", c);
            }
        });
        let lista: Vec<Cierre> = self.datos.cierres.iter().rev().cloned().collect();
        let ancha = ui.available_width() >= 700.0;
        let mut abrir: Option<String> = None;
        let this = &*self;
        let mut t = TableBuilder::new(ui).striped(true).sense(egui::Sense::click()).cell_layout(Layout::left_to_right(Align::Center)).column(Column::exact(96.0)).column(Column::remainder().at_least(90.0).clip(true)).column(Column::exact(130.0));
        if ancha {
            t = t.column(Column::exact(120.0)).column(Column::exact(120.0));
        }
        t.header(26.0, |mut h| {
            let mut c = |s: &str| {
                h.col(|ui| {
                    ui.label(RichText::new(s.to_uppercase()).small().strong().color(p.texto2));
                });
            };
            c(idioma.t("Date", "Fecha"));
            c(idioma.t("Result", "Resultado"));
            c(idioma.t("Counted", "Contado"));
            if ancha {
                c(idioma.t("In", "Entradas"));
                c(idioma.t("Out", "Salidas"));
            }
        })
        .body(|body| {
            body.rows(34.0, lista.len(), |mut row| {
                let c = &lista[row.index()];
                let (txt, col) = this.texto_dif(c.diferencia, p);
                row.col(|ui| {
                    ui.label(&c.fecha);
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(RichText::new(txt).strong().color(col)).truncate().selectable(false));
                });
                row.col(|ui| {
                    ui.label(m.fmt(c.contado));
                });
                if ancha {
                    row.col(|ui| {
                        ui.label(RichText::new(m.fmt(c.entradas)).color(p.exito));
                    });
                    row.col(|ui| {
                        ui.label(RichText::new(m.fmt(c.salidas)).color(p.peligro));
                    });
                }
                if row.response().clicked() {
                    abrir = Some(c.fecha.clone());
                }
            });
        });
        if let Some(f) = abrir {
            self.detalle = if self.detalle.as_deref() == Some(&f) { None } else { Some(f) };
        }
    }

    fn analisis(&mut self, ui: &mut egui::Ui, p: &Paleta) {
        let m = self.m();
        let idioma = self.idioma;
        let hoy = logica::hoy();
        let mes = self.hoy[..7].to_string();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let items = vec![(self.t("Average ticket (this month)", "Ticket promedio (este mes)").to_string(), m.fmt(self.datos.ticket_promedio(&mes)), None, self.t("Sales entries", "Entradas de venta").to_string())];
            self.fila_cifras(ui, &items, p);
            ui.add_space(8.0);
            let this = &*self;
            let presup = |ui: &mut egui::Ui| {
                comun::tarjeta(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(idioma.t("Budget vs actual (this month)", "Presupuesto vs real (este mes)")).strong());
                    for r in this.datos.presupuesto(&mes) {
                        let col = match logica::banda(r.pct) {
                            Banda::Ok => p.exito,
                            Banda::Atencion => p.aviso,
                            Banda::Excedido => p.peligro,
                        };
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(&r.nombre).truncate());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add(egui::Label::new(RichText::new(format!("{} / {}", m.fmt(r.ejecutado), m.fmt(r.asignado))).small().color(p.texto2)).truncate());
                            });
                        });
                        ui.add(egui::ProgressBar::new((r.pct as f32 / 100.0).clamp(0.0, 1.0)).fill(col).desired_height(6.0));
                    }
                });
            };
            let flujo = |ui: &mut egui::Ui| {
                comun::tarjeta(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(idioma.t("7-day cash flow (receivable - payable due)", "Flujo de 7 días (por cobrar - por pagar)")).strong());
                    for (d, s) in this.datos.flujo_7(hoy) {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(d.format("%a %d").to_string()).color(p.texto2));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(m.fmt(s)).strong().color(if s >= 0 { p.exito } else { p.peligro }));
                            });
                        });
                    }
                    ui.separator();
                    ui.label(RichText::new(idioma.t("Upcoming due dates", "Vencimientos próximos")).strong());
                    let v = this.datos.vencimientos_proximos(hoy);
                    if v.is_empty() {
                        ui.label(RichText::new(idioma.t("Nothing due soon.", "Sin vencimientos próximos.")).color(p.texto2));
                    }
                    for (c, d) in v {
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(format!("{}: {}", c.tercero, c.concepto)).truncate());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(format!("{d} d")).color(p.aviso)));
                        });
                    }
                });
            };
            if ui.available_width() >= 760.0 {
                ui.columns(2, |c| {
                    presup(&mut c[0]);
                    flujo(&mut c[1]);
                });
            } else {
                presup(ui);
                ui.add_space(8.0);
                flujo(ui);
            }
        });
    }

    fn ajustes(&mut self, ui: &mut egui::Ui, p: &Paleta) {
        let idioma = self.idioma;
        let m = self.m();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(640.0);
            comun::tarjeta(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(idioma.t("Currency and alerts", "Moneda y alertas")).strong());
                ui.add(egui::Label::new(RichText::new(idioma.t("Amounts are stored as whole units (pesos or cents). Changing the currency changes how they are shown and typed.", "Los importes se guardan como enteros (pesos o centavos). Cambiar la moneda cambia cómo se muestran y se escriben.")).small().color(p.texto2)).wrap());
                egui::ComboBox::from_id_salt("moneda").selected_text(m.codigo()).show_ui(ui, |ui| {
                    for x in Moneda::TODAS {
                        if ui.selectable_value(&mut self.datos.moneda, x, format!("{} · {}", x.codigo(), x.fmt(123_456))).changed() {
                            self.datos.conteo.clear();
                            self.sucio = true;
                        }
                    }
                });
                let m = self.m();
                let mut v = m.plano(self.datos.config.alerta_sobregiro);
                ui.label(RichText::new(idioma.t("Low-balance alert below", "Alerta de saldo bajo por debajo de")).small().color(p.texto2));
                if ui.add(egui::TextEdit::singleline(&mut v).desired_width(140.0)).changed()
                    && let Some(x) = m.parse(&v)
                {
                    self.datos.config.alerta_sobregiro = x;
                    self.sucio = true;
                }
                ui.label(RichText::new(idioma.t("Days to warn before a due date", "Días de aviso antes del vencimiento")).small().color(p.texto2));
                let mut d = self.datos.config.dias_alerta;
                if ui.add(egui::DragValue::new(&mut d).range(0..=60)).changed() {
                    self.datos.config.dias_alerta = d;
                    self.sucio = true;
                }
                ui.label(RichText::new(idioma.t("Monthly budget per category", "Presupuesto mensual por rubro")).small().color(p.texto2));
                for r in &mut self.datos.config.rubros {
                    ui.horizontal(|ui| {
                        ui.add_sized([120.0, 24.0], egui::Label::new(&r.nombre).truncate());
                        let mut s = m.plano(r.asignado);
                        if ui.add(egui::TextEdit::singleline(&mut s).desired_width(140.0)).changed()
                            && let Some(x) = m.parse(&s)
                        {
                            r.asignado = x.max(0);
                            self.sucio = true;
                        }
                    });
                }
            });
            ui.add_space(8.0);
            comun::tarjeta(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("CSV (Excel)").strong());
                ui.add(egui::Label::new(RichText::new(idioma.t("Importing adds rows and skips exact duplicates. Drop a .csv on the window to import movements.", "Al importar se agregan filas y se omiten los duplicados exactos. Suelta un .csv en la ventana para importar movimientos.")).small().color(p.texto2)).wrap());
                ui.horizontal_wrapped(|ui| {
                    if ui.button(idioma.t("Export movements", "Exportar movimientos")).clicked() {
                        let c = self.datos.movimientos_csv(idioma);
                        self.exportar("movements.csv", "CSV", c);
                    }
                    if ui.button(idioma.t("Export accounts", "Exportar cuentas")).clicked() {
                        let c = self.datos.cuentas_csv(idioma);
                        self.exportar("accounts.csv", "CSV", c);
                    }
                    if ui.button(idioma.t("Export closings", "Exportar cierres")).clicked() {
                        let c = self.datos.cierres_csv(idioma);
                        self.exportar("closings.csv", "CSV", c);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button(idioma.t("Import movements", "Importar movimientos")).clicked() {
                        self.importar_csv(None, false);
                    }
                    if ui.button(idioma.t("Import accounts", "Importar cuentas")).clicked() {
                        self.importar_csv(None, true);
                    }
                });
            });
            ui.add_space(8.0);
            comun::tarjeta(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(idioma.t("Backup", "Copia de seguridad")).strong());
                ui.horizontal_wrapped(|ui| {
                    if ui.button(idioma.t("Export backup", "Exportar copia")).clicked() {
                        match serde_json::to_string_pretty(&self.datos) {
                            Ok(s) => self.exportar("cierre-backup.json", "JSON", s),
                            Err(e) => self.aviso.error(e.to_string()),
                        }
                    }
                    if ui.button(idioma.t("Import backup", "Importar copia")).clicked() {
                        self.importar_copia();
                    }
                });
                ui.add(egui::Label::new(RichText::new(format!("{} {}", idioma.t("Data folder:", "Carpeta de datos:"), comun::ruta_datos(MARCA.id, ARCHIVO).display())).small().color(p.texto2)).wrap());
            });
        });
    }

    fn modales(&mut self, ctx: &egui::Context, p: &Paleta) {
        let idioma = self.idioma;
        let m = self.m();
        // Abono
        if self.abono.is_some() {
            let mut decision = None;
            let cuenta = self.abono.as_ref().and_then(|a| self.datos.cuentas.iter().find(|c| c.id == a.id)).cloned();
            egui::Modal::new(egui::Id::unique("abono")).show(ctx, |ui| {
                ui.set_width(340.0);
                if let (Some(c), Some(a)) = (&cuenta, self.abono.as_mut()) {
                    ui.heading(if c.lado == Lado::Cobrar { idioma.t("Record a collection", "Registrar un cobro") } else { idioma.t("Record a payment", "Registrar un pago") });
                    ui.label(format!("{} · {} {}", c.tercero, idioma.t("balance", "saldo"), m.fmt(c.saldo())));
                    ui.label(RichText::new(idioma.t("Amount (partial payments allowed)", "Monto (se permiten abonos parciales)")).small().color(p.texto2));
                    let r = ui.add(egui::TextEdit::singleline(&mut a.monto).desired_width(f32::INFINITY));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        decision = Some(true);
                    }
                    ui.checkbox(&mut a.en_caja, idioma.t("Also record it in today's register", "Anotarlo también en la caja de hoy"));
                    if a.en_caja {
                        ui.horizontal_wrapped(|ui| {
                            for mt in Metodo::TODOS {
                                ui.selectable_value(&mut a.metodo, mt, mt.nombre(idioma));
                            }
                        });
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button(idioma.t("Cancel", "Cancelar")).clicked() {
                        decision = Some(false);
                    }
                    if comun::boton_primario(ui, idioma.t("Save", "Guardar")).clicked() {
                        decision = Some(true);
                    }
                });
            });
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                decision = Some(false);
            }
            match decision {
                Some(true) => {
                    if let Some(a) = self.abono.take() {
                        match m.parse(&a.monto) {
                            None => {
                                self.fallo(E::Monto);
                                self.abono = Some(a);
                            }
                            Some(v) => match self.datos.abonar(a.id, v, a.en_caja.then_some(a.metodo), logica::ahora()) {
                                Ok(r) => {
                                    self.sucio = true;
                                    let msg = if r.saldo == 0 { idioma.t("Settled.", "Saldada.") } else { idioma.t("Partial payment saved.", "Abono guardado.") };
                                    self.aviso.ok(msg.to_string());
                                }
                                Err(x) => {
                                    self.fallo(x);
                                    self.abono = Some(a);
                                }
                            },
                        }
                    }
                }
                Some(false) => self.abono = None,
                None => {}
            }
            return;
        }
        let Some(c) = &self.confirma else { return };
        let (titulo, texto, boton, peligro) = match c {
            Confirma::Copia(d) => (
                idioma.t("Replace all data with this backup?", "¿Reemplazar todos los datos con esta copia?").to_string(),
                format!("{} {}, {} {}, {} {}", idioma.t("The backup has", "La copia tiene"), d.movimientos.len(), idioma.t("movements", "movimientos"), d.cuentas.len(), idioma.t("accounts and", "cuentas y"), d.cierres.len()) + idioma.t(" closings. Current data will be replaced.", " cierres. Los datos actuales se reemplazarán."),
                idioma.t("Replace", "Reemplazar"),
                true,
            ),
            Confirma::Movs(_) => (idioma.t("Import movements?", "¿Importar movimientos?").to_string(), idioma.t("New rows are added; exact duplicates are skipped.", "Se agregan las filas nuevas; los duplicados exactos se omiten.").to_string(), idioma.t("Import", "Importar"), false),
            Confirma::Cuentas(_) => (idioma.t("Import accounts?", "¿Importar cuentas?").to_string(), idioma.t("New rows are added; exact duplicates are skipped.", "Se agregan las filas nuevas; los duplicados exactos se omiten.").to_string(), idioma.t("Import", "Importar"), false),
            Confirma::Reabrir(f) => (idioma.t("Reopen this day?", "¿Reabrir este día?").to_string(), format!("{f}: {}", idioma.t("the closing is removed so you can edit the day and close it again.", "se quita el cierre para que puedas editar el día y cerrarlo de nuevo.")), idioma.t("Reopen", "Reabrir"), false),
            Confirma::BorrarMov(_) => (idioma.t("Delete this movement?", "¿Eliminar este movimiento?").to_string(), idioma.t("It is removed from today's register.", "Se quita de la caja de hoy.").to_string(), idioma.t("Delete", "Eliminar"), true),
        };
        let mut decision = None;
        egui::Modal::new(egui::Id::unique("confirmar")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(titulo);
            ui.add(egui::Label::new(texto).wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(idioma.t("Cancel", "Cancelar")).clicked() {
                    decision = Some(false);
                }
                let b = if peligro { ui.add(egui::Button::new(RichText::new(boton).color(p.peligro))) } else { comun::boton_primario(ui, boton) };
                if b.clicked() {
                    decision = Some(true);
                }
            });
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            decision = Some(false);
        }
        match (decision, self.confirma.take()) {
            (Some(true), Some(Confirma::Copia(d))) => {
                let actual = self.idioma;
                self.datos = *d;
                self.idioma = self.datos.idioma.unwrap_or(actual);
                self.datos.idioma = Some(self.idioma);
                self.ok("Backup restored.", "Copia restaurada.");
            }
            (Some(true), Some(Confirma::Movs(s))) => match self.datos.importar_movimientos(&s) {
                Ok((n, o)) => self.resumen_import(n, o),
                Err(_) => self.aviso.error(idioma.t("The CSV needs at least Date and Amount columns.", "El CSV necesita al menos las columnas Fecha y Monto.").to_string()),
            },
            (Some(true), Some(Confirma::Cuentas(s))) => match self.datos.importar_cuentas(&s) {
                Ok((n, o)) => self.resumen_import(n, o),
                Err(_) => self.aviso.error(idioma.t("The CSV needs Side, Party, Amount and Due columns.", "El CSV necesita las columnas Lado, Tercero, Monto y Vencimiento.").to_string()),
            },
            (Some(true), Some(Confirma::Reabrir(f))) => {
                self.datos.reabrir(&f);
                self.ok("Day reopened.", "Día reabierto.");
            }
            (Some(true), Some(Confirma::BorrarMov(id))) => match self.datos.eliminar_mov(id) {
                Ok(()) => self.ok("Movement deleted.", "Movimiento eliminado."),
                Err(x) => self.fallo(x),
            },
            (None, c) => self.confirma = c,
            _ => {}
        }
    }

    fn resumen_import(&mut self, n: usize, o: usize) {
        self.sucio = true;
        let m = format!("{}: {n} {}, {o} {}", self.t("Imported", "Importado"), self.t("new", "nuevos"), self.t("skipped", "omitidos"));
        self.aviso.ok(m);
    }

    fn detalle_cierre(&mut self, ctx: &egui::Context, p: &Paleta) {
        let Some(f) = self.detalle.clone() else { return };
        let Some(c) = self.datos.cierre(&f).cloned() else {
            self.detalle = None;
            return;
        };
        let (m, idioma) = (self.m(), self.idioma);
        let mut cerrar = false;
        let mut reabrir = false;
        egui::Window::new(format!("{} {}", idioma.t("Closing", "Cierre"), c.fecha)).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).default_width(340.0).show(ctx, |ui| {
            ui.set_max_width(340.0);
            let filas = [
                (idioma.t("Opening float", "Apertura"), c.base),
                (idioma.t("Total in", "Entradas"), c.entradas),
                (idioma.t("Total out", "Salidas"), c.salidas),
                (idioma.t("Expected cash", "Efectivo esperado"), c.esperado),
                (idioma.t("Counted cash", "Efectivo contado"), c.contado),
            ];
            for (n, v) in filas {
                ui.horizontal(|ui| {
                    ui.label(n);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(m.fmt(v)).strong()));
                });
            }
            for (mt, v) in &c.por_metodo {
                if *v != 0 {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} ({})", mt.nombre(idioma), idioma.t("net", "neto"))).small().color(p.texto2));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(m.fmt(*v)).small()));
                    });
                }
            }
            let (txt, col) = self.texto_dif(c.diferencia, p);
            ui.label(RichText::new(txt).size(18.0).strong().color(col));
            if !c.nota.is_empty() {
                ui.add(egui::Label::new(RichText::new(&c.nota).italics()).wrap());
            }
            ui.horizontal(|ui| {
                if ui.button(idioma.t("Close", "Cerrar")).clicked() {
                    cerrar = true;
                }
                if ui.button(idioma.t("Reopen day", "Reabrir día")).clicked() {
                    reabrir = true;
                }
            });
        });
        if cerrar {
            self.detalle = None;
        }
        if reabrir {
            self.detalle = None;
            self.confirma = Some(Confirma::Reabrir(f));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = Paleta::actual(&ctx);
        if self.hoy != logica::fecha_str(logica::hoy()) && !comun::captura_activa() {
            self.hoy = logica::fecha_str(logica::hoy());
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::N)) {
            self.vista = Vista::Caja;
        }
        let soltado = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"))));
        if soltado.is_some() {
            self.importar_csv(soltado, false);
        }
        self.barra(ui, &p);
        egui::Panel::bottom("estado").show(ui, |ui| {
            ui.horizontal(|ui| {
                self.aviso.mostrar(ui);
                let n = format!("{} · {}", self.hoy, self.datos.moneda.codigo());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(n).small().color(p.texto2)));
            });
        });
        egui::CentralPanel::default().show(ui, |ui| match self.vista {
            Vista::Caja => self.caja(ui, &p),
            Vista::Cuentas => self.cuentas(ui, &p),
            Vista::Cierre => self.conteo(ui, &p),
            Vista::Historial => self.historial(ui, &p),
            Vista::Analisis => self.analisis(ui, &p),
            Vista::Ajustes => self.ajustes(ui, &p),
        });
        self.detalle_cierre(&ctx, &p);
        self.modales(&ctx, &p);
        if self.sucio {
            self.sucio = false;
            if let Err(e) = comun::guardar(MARCA.id, ARCHIVO, &self.datos) {
                let m = format!("{}: {e}", self.t("Could not save data", "No se pudieron guardar los datos"));
                self.aviso.error(m);
            }
        }
    }
}

fn main() -> eframe::Result {
    comun::ejecutar(MARCA, |_| App::new())
}
