//! Lógica pura de Cierre (cuadre de caja): movimientos por método, apertura con base, cuentas por cobrar/pagar,
//! arqueo por denominaciones, cierre con diferencia, análisis y CSV. Sin egui. Dinero en enteros (unidad menor).
//!
//! Los cálculos replican los de la app original (app.js): saldo de hoy, proyectado = saldo / día del mes * 30,
//! alerta si saldo < sobregiro, ticket promedio de «venta*», presupuesto por rubro (categoría contiene el rubro),
//! flujo a 7 días con vencidos, vencimientos próximos (0..=días de alerta) y diferencia = físico - sistema.

use crate::csvx;
use crate::dinero::Moneda;
use chrono::{Duration, NaiveDate};
use comun::Idioma;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Metodo {
    #[default]
    Efectivo,
    Tarjeta,
    Transferencia,
    Otro,
}

impl Metodo {
    pub const TODOS: [Metodo; 4] = [Metodo::Efectivo, Metodo::Tarjeta, Metodo::Transferencia, Metodo::Otro];
    pub fn clave(self) -> &'static str {
        match self {
            Metodo::Efectivo => "cash",
            Metodo::Tarjeta => "card",
            Metodo::Transferencia => "transfer",
            Metodo::Otro => "other",
        }
    }
    pub fn nombre(self, i: Idioma) -> &'static str {
        match self {
            Metodo::Efectivo => i.t("Cash", "Efectivo"),
            Metodo::Tarjeta => i.t("Card", "Tarjeta"),
            Metodo::Transferencia => i.t("Transfer", "Transferencia"),
            Metodo::Otro => i.t("Other", "Otro"),
        }
    }
    pub fn desde_texto(s: &str) -> Option<Metodo> {
        let s = s.trim().to_lowercase();
        Metodo::TODOS.into_iter().find(|m| m.clave() == s || [Idioma::En, Idioma::Es].iter().any(|i| m.nombre(*i).to_lowercase() == s))
    }
}

pub const CATEGORIAS_ENTRADA: [&str; 3] = ["venta", "cobranza", "otros_ing"];
pub const CATEGORIAS_SALIDA: [&str; 6] = ["inventario", "servicios", "nomina", "impuestos", "proveedor", "otros_egr"];

pub fn categoria_nombre(k: &str, i: Idioma) -> String {
    match k {
        "venta" => i.t("Sales", "Ventas"),
        "cobranza" => i.t("Collections", "Cobranza"),
        "otros_ing" => i.t("Other income", "Otros ingresos"),
        "inventario" => i.t("Inventory purchase", "Compra de inventario"),
        "servicios" => i.t("Utilities and services", "Servicios"),
        "nomina" => i.t("Payroll", "Nómina"),
        "impuestos" => i.t("Taxes", "Impuestos"),
        "proveedor" => i.t("Supplier payment", "Pago a proveedor"),
        "otros_egr" => i.t("Other expenses", "Otros egresos"),
        otro => return otro.to_string(),
    }
    .to_string()
}

fn categoria_desde_texto(s: &str) -> String {
    let s = s.trim().to_lowercase();
    CATEGORIAS_ENTRADA
        .iter()
        .chain(CATEGORIAS_SALIDA.iter())
        .find(|k| **k == s || [Idioma::En, Idioma::Es].iter().any(|i| categoria_nombre(k, *i).to_lowercase() == s))
        .map(|k| k.to_string())
        .unwrap_or(s)
}

/// Billetes ('b') y monedas ('m') de cada moneda, de mayor a menor, en unidad menor. Colombia: billetes de 1.000 a 100.000.
pub fn denominaciones(m: Moneda) -> Vec<(char, i64)> {
    let (b, mo): (&[i64], &[i64]) = match m {
        Moneda::Cop => (&[100_000, 50_000, 20_000, 10_000, 5_000, 2_000, 1_000], &[1_000, 500, 200, 100, 50]),
        Moneda::Usd => (&[10_000, 5_000, 2_000, 1_000, 500, 200, 100], &[100, 25, 10, 5, 1]),
        Moneda::Eur => (&[50_000, 20_000, 10_000, 5_000, 2_000, 1_000, 500], &[200, 100, 50, 20, 10, 5, 2, 1]),
        Moneda::Mxn => (&[100_000, 50_000, 20_000, 10_000, 5_000, 2_000], &[2_000, 1_000, 500, 200, 100, 50]),
    };
    b.iter().map(|v| ('b', *v)).chain(mo.iter().map(|v| ('m', *v))).collect()
}

pub fn clave_denom(tipo: char, v: i64) -> String {
    format!("{tipo}{v}")
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mov {
    pub id: u64,
    pub fecha: String,
    pub hora: String,
    /// Con signo, como el original: entradas positivas, salidas negativas.
    pub monto: i64,
    pub metodo: Metodo,
    pub categoria: String,
    pub concepto: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Lado {
    #[default]
    Cobrar,
    Pagar,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cuenta {
    pub id: u64,
    pub lado: Lado,
    pub tercero: String,
    pub concepto: String,
    pub monto: i64,
    pub pagado: i64,
    pub vencimiento: String,
    pub creado: String,
}

impl Cuenta {
    pub fn saldo(&self) -> i64 {
        (self.monto - self.pagado).max(0)
    }
    pub fn pagada(&self) -> bool {
        self.pagado >= self.monto
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rubro {
    pub nombre: String,
    pub asignado: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub alerta_sobregiro: i64,
    pub dias_alerta: i64,
    pub rubros: Vec<Rubro>,
}

impl Default for Config {
    fn default() -> Self {
        let r = |n: &str, a| Rubro { nombre: n.into(), asignado: a };
        Self {
            alerta_sobregiro: 100_000,
            dias_alerta: 3,
            rubros: vec![r("Inventario", 5_000_000), r("Servicios", 1_500_000), r("Nomina", 3_000_000), r("Impuestos", 1_000_000), r("Otros", 500_000)],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Apertura {
    pub fecha: String,
    pub base: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cierre {
    pub fecha: String,
    pub hora: String,
    pub base: i64,
    pub entradas: i64,
    pub salidas: i64,
    pub esperado: i64,
    pub contado: i64,
    /// contado - esperado: positivo = sobrante, negativo = faltante.
    pub diferencia: i64,
    pub por_metodo: Vec<(Metodo, i64)>,
    pub conteo: BTreeMap<String, u32>,
    pub nota: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Datos {
    pub movimientos: Vec<Mov>,
    pub cuentas: Vec<Cuenta>,
    pub aperturas: Vec<Apertura>,
    pub cierres: Vec<Cierre>,
    pub config: Config,
    pub moneda: Moneda,
    pub idioma: Option<Idioma>,
    pub sig_id: u64,
    /// Conteo en curso (no se pierde si se cierra la app antes de cerrar la caja).
    pub conteo: BTreeMap<String, u32>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Err {
    Monto,
    SinCategoria,
    DiaCerrado,
    YaCerrado,
    Tercero,
    Fecha,
    NoExiste,
    Excede { saldo: i64 },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Banda {
    Ok,
    Atencion,
    Excedido,
}

#[derive(Debug, PartialEq, Eq)]
pub enum EstadoCuenta {
    Vencida,
    Proxima(i64),
    Normal,
}

#[derive(Debug, PartialEq, Eq)]
pub struct FilaPresupuesto {
    pub nombre: String,
    pub asignado: i64,
    pub ejecutado: i64,
    pub pct: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Abonado {
    pub saldo: i64,
    pub en_caja: bool,
}

pub fn fecha_str(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn hoy() -> NaiveDate {
    chrono::Local::now().date_naive()
}

pub fn ahora() -> (String, String) {
    let n = chrono::Local::now();
    (n.format("%Y-%m-%d").to_string(), n.format("%H:%M").to_string())
}

pub fn parse_fecha(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()
}

/// saldo / día del mes * 30 (como el original; día 1 = saldo * 30).
pub fn proyectado(saldo: i64, dia_del_mes: u32) -> i64 {
    let v = saldo as i128 * 30 / dia_del_mes.max(1) as i128;
    v.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

pub fn banda(pct: i64) -> Banda {
    if pct > 100 {
        Banda::Excedido
    } else if pct > 80 {
        Banda::Atencion
    } else {
        Banda::Ok
    }
}

impl Datos {
    fn id_nuevo(&mut self) -> u64 {
        self.sig_id = self.sig_id.max(1);
        self.sig_id += 1;
        self.sig_id - 1
    }

    // ---- Caja del día ----

    fn del_dia<'a>(&'a self, fecha: &'a str) -> impl Iterator<Item = &'a Mov> {
        self.movimientos.iter().filter(move |m| m.fecha == fecha)
    }

    pub fn entradas(&self, fecha: &str) -> i64 {
        self.del_dia(fecha).filter(|m| m.monto > 0).fold(0i64, |a, m| a.saturating_add(m.monto))
    }

    pub fn salidas(&self, fecha: &str) -> i64 {
        self.del_dia(fecha).filter(|m| m.monto < 0).fold(0i64, |a, m| a.saturating_add(m.monto.saturating_abs()))
    }

    pub fn saldo(&self, fecha: &str) -> i64 {
        self.entradas(fecha).saturating_sub(self.salidas(fecha))
    }

    pub fn alerta_baja(&self, saldo: i64) -> bool {
        saldo < self.config.alerta_sobregiro
    }

    /// (método, entradas, salidas) del día.
    pub fn por_metodo(&self, fecha: &str) -> Vec<(Metodo, i64, i64)> {
        Metodo::TODOS
            .iter()
            .map(|&mt| {
                let ent = self.del_dia(fecha).filter(|m| m.metodo == mt && m.monto > 0).map(|m| m.monto).sum();
                let sal = self.del_dia(fecha).filter(|m| m.metodo == mt && m.monto < 0).map(|m| -m.monto).sum();
                (mt, ent, sal)
            })
            .collect()
    }

    pub fn apertura(&self, fecha: &str) -> Option<i64> {
        self.aperturas.iter().find(|a| a.fecha == fecha).map(|a| a.base)
    }

    pub fn cierre(&self, fecha: &str) -> Option<&Cierre> {
        self.cierres.iter().find(|c| c.fecha == fecha)
    }

    pub fn abrir(&mut self, fecha: &str, base: i64) -> Result<(), Err> {
        if base < 0 {
            return Err(Err::Monto);
        }
        if self.cierre(fecha).is_some() {
            return Err(Err::DiaCerrado);
        }
        match self.aperturas.iter_mut().find(|a| a.fecha == fecha) {
            Some(a) => a.base = base,
            None => self.aperturas.push(Apertura { fecha: fecha.into(), base }),
        }
        Ok(())
    }

    /// Efectivo que debería haber en el cajón: base + entradas en efectivo - salidas en efectivo.
    pub fn esperado_efectivo(&self, fecha: &str) -> i64 {
        let neto: i64 = self.del_dia(fecha).filter(|m| m.metodo == Metodo::Efectivo).fold(0i64, |a, m| a.saturating_add(m.monto));
        self.apertura(fecha).unwrap_or(0).saturating_add(neto)
    }

    pub fn registrar(&mut self, entrada: bool, monto: i64, metodo: Metodo, categoria: &str, concepto: &str, ahora: (String, String)) -> Result<u64, Err> {
        if monto <= 0 {
            return Err(Err::Monto);
        }
        if categoria.trim().is_empty() {
            return Err(Err::SinCategoria);
        }
        if self.cierre(&ahora.0).is_some() {
            return Err(Err::DiaCerrado);
        }
        let id = self.id_nuevo();
        self.movimientos.push(Mov { id, fecha: ahora.0, hora: ahora.1, monto: if entrada { monto } else { -monto }, metodo, categoria: categoria.trim().into(), concepto: concepto.trim().into() });
        Ok(id)
    }

    pub fn eliminar_mov(&mut self, id: u64) -> Result<(), Err> {
        let m = self.movimientos.iter().find(|m| m.id == id).ok_or(Err::NoExiste)?;
        if self.cierre(&m.fecha).is_some() {
            return Err(Err::DiaCerrado);
        }
        self.movimientos.retain(|m| m.id != id);
        Ok(())
    }

    // ---- Arqueo y cierre ----

    pub fn total_conteo(conteo: &BTreeMap<String, u32>, moneda: Moneda) -> i64 {
        denominaciones(moneda).iter().fold(0i64, |a, &(t, v)| a.saturating_add(v.saturating_mul(*conteo.get(&clave_denom(t, v)).unwrap_or(&0) as i64)))
    }

    pub fn cerrar(&mut self, fecha: &str, hora: &str, nota: &str) -> Result<Cierre, Err> {
        if self.cierre(fecha).is_some() {
            return Err(Err::YaCerrado);
        }
        let contado = Self::total_conteo(&self.conteo, self.moneda);
        let esperado = self.esperado_efectivo(fecha);
        let c = Cierre {
            fecha: fecha.into(),
            hora: hora.into(),
            base: self.apertura(fecha).unwrap_or(0),
            entradas: self.entradas(fecha),
            salidas: self.salidas(fecha),
            esperado,
            contado,
            diferencia: contado.saturating_sub(esperado),
            por_metodo: self.por_metodo(fecha).into_iter().map(|(m, e, s)| (m, e - s)).collect(),
            conteo: self.conteo.clone(),
            nota: nota.trim().into(),
        };
        self.cierres.push(c.clone());
        self.cierres.sort_by(|a, b| a.fecha.cmp(&b.fecha));
        self.conteo.clear();
        Ok(c)
    }

    /// Deshace el cierre del día (el historial de ese día vuelve a estar abierto).
    pub fn reabrir(&mut self, fecha: &str) {
        if let Some(c) = self.cierre(fecha).cloned() {
            self.conteo = c.conteo;
        }
        self.cierres.retain(|c| c.fecha != fecha);
    }

    // ---- Cuentas ----

    pub fn nueva_cuenta(&mut self, lado: Lado, tercero: &str, concepto: &str, monto: i64, vencimiento: &str, hoy: NaiveDate) -> Result<u64, Err> {
        if tercero.trim().is_empty() {
            return Err(Err::Tercero);
        }
        if monto <= 0 {
            return Err(Err::Monto);
        }
        let v = parse_fecha(vencimiento).ok_or(Err::Fecha)?;
        let id = self.id_nuevo();
        self.cuentas.push(Cuenta { id, lado, tercero: tercero.trim().into(), concepto: concepto.trim().into(), monto, pagado: 0, vencimiento: fecha_str(v), creado: fecha_str(hoy) });
        Ok(id)
    }

    /// Abono parcial o total. Si `metodo` viene, el cobro/pago también se anota en la caja de hoy (cobranza / proveedor).
    pub fn abonar(&mut self, id: u64, monto: i64, metodo: Option<Metodo>, ahora: (String, String)) -> Result<Abonado, Err> {
        let c = self.cuentas.iter().find(|c| c.id == id).ok_or(Err::NoExiste)?;
        if monto <= 0 {
            return Err(Err::Monto);
        }
        if monto > c.saldo() {
            return Err(Err::Excede { saldo: c.saldo() });
        }
        let (lado, nombre) = (c.lado, c.tercero.clone());
        if let Some(c) = self.cuentas.iter_mut().find(|c| c.id == id) {
            c.pagado += monto;
        }
        let saldo = self.cuentas.iter().find(|c| c.id == id).map(|c| c.saldo()).unwrap_or(0);
        let en_caja = match metodo {
            Some(m) => {
                let (entrada, cat) = if lado == Lado::Cobrar { (true, "cobranza") } else { (false, "proveedor") };
                self.registrar(entrada, monto, m, cat, &nombre, ahora).is_ok()
            }
            None => false,
        };
        Ok(Abonado { saldo, en_caja })
    }

    pub fn total_pendiente(&self, lado: Lado) -> i64 {
        self.cuentas.iter().filter(|c| c.lado == lado && !c.pagada()).fold(0i64, |a, c| a.saturating_add(c.saldo()))
    }

    /// Pendientes de un lado, las que vencen antes primero.
    pub fn pendientes(&self, lado: Lado) -> Vec<&Cuenta> {
        let mut v: Vec<&Cuenta> = self.cuentas.iter().filter(|c| c.lado == lado && !c.pagada()).collect();
        v.sort_by(|a, b| a.vencimiento.cmp(&b.vencimiento));
        v
    }

    pub fn dias_hasta(venc: &str, hoy: NaiveDate) -> Option<i64> {
        parse_fecha(venc).map(|v| (v - hoy).num_days())
    }

    pub fn estado_cuenta(&self, c: &Cuenta, hoy: NaiveDate) -> EstadoCuenta {
        match Self::dias_hasta(&c.vencimiento, hoy) {
            Some(d) if d < 0 => EstadoCuenta::Vencida,
            Some(d) if d <= self.config.dias_alerta => EstadoCuenta::Proxima(d),
            _ => EstadoCuenta::Normal,
        }
    }

    /// Cuentas (de cobrar y pagar) que vencen entre hoy y los días de alerta.
    pub fn vencimientos_proximos(&self, hoy: NaiveDate) -> Vec<(&Cuenta, i64)> {
        let mut v: Vec<(&Cuenta, i64)> =
            self.cuentas.iter().filter(|c| !c.pagada()).filter_map(|c| Self::dias_hasta(&c.vencimiento, hoy).filter(|d| *d >= 0 && *d <= self.config.dias_alerta).map(|d| (c, d))).collect();
        v.sort_by_key(|x| x.1);
        v
    }

    /// Por cobrar menos por pagar acumulado (incluye vencidas) para hoy y los 6 días siguientes.
    pub fn flujo_7(&self, hoy: NaiveDate) -> Vec<(NaiveDate, i64)> {
        (0..7)
            .map(|i| {
                let d = hoy + Duration::days(i);
                let suma = |lado| self.cuentas.iter().filter(|c| c.lado == lado && !c.pagada() && parse_fecha(&c.vencimiento).is_some_and(|v| v <= d)).fold(0i64, |a, c| a.saturating_add(c.saldo()));
                (d, suma(Lado::Cobrar).saturating_sub(suma(Lado::Pagar)))
            })
            .collect()
    }

    // ---- Análisis del mes (mes = «AAAA-MM») ----

    fn del_mes<'a>(&'a self, mes: &'a str) -> impl Iterator<Item = &'a Mov> {
        self.movimientos.iter().filter(move |m| m.fecha.starts_with(mes))
    }

    pub fn ticket_promedio(&self, mes: &str) -> i64 {
        let ventas: Vec<&Mov> = self.del_mes(mes).filter(|m| m.categoria.contains("venta")).collect();
        if ventas.is_empty() {
            return 0;
        }
        let total: i64 = ventas.iter().filter(|m| m.monto > 0).map(|m| m.monto).sum();
        total / ventas.len() as i64
    }

    pub fn presupuesto(&self, mes: &str) -> Vec<FilaPresupuesto> {
        self.config
            .rubros
            .iter()
            .map(|r| {
                let clave = r.nombre.to_lowercase();
                let ejecutado: i64 = self.del_mes(mes).filter(|m| m.monto < 0 && m.categoria.contains(&clave)).map(|m| -m.monto).sum();
                let pct = if r.asignado > 0 { (ejecutado as i128 * 100 / r.asignado as i128) as i64 } else { 0 };
                FilaPresupuesto { nombre: r.nombre.clone(), asignado: r.asignado, ejecutado, pct }
            })
            .collect()
    }

    // ---- CSV ----

    pub fn movimientos_csv(&self, i: Idioma) -> String {
        let t = |a, b| i.t(a, b).to_string();
        let mut f = vec![vec![t("Date", "Fecha"), t("Time", "Hora"), t("Type", "Tipo"), t("Method", "Método"), t("Category", "Categoría"), t("Concept", "Concepto"), t("Amount", "Monto")]];
        for m in &self.movimientos {
            f.push(vec![m.fecha.clone(), m.hora.clone(), if m.monto >= 0 { t("In", "Entrada") } else { t("Out", "Salida") }, m.metodo.nombre(i).into(), categoria_nombre(&m.categoria, i), m.concepto.clone(), self.moneda.plano(m.monto)]);
        }
        csvx::escribir(&f)
    }

    /// Agrega movimientos de un CSV; salta las filas idénticas a una existente. Devuelve (nuevos, omitidos).
    pub fn importar_movimientos(&mut self, texto: &str) -> Result<(usize, usize), String> {
        let filas = csvx::leer(texto);
        let cab = filas.first().ok_or("empty")?;
        let col = |n: &[&str]| cab.iter().position(|c| n.contains(&c.trim().to_lowercase().as_str()));
        let (Some(cf), Some(cm)) = (col(&["date", "fecha"]), col(&["amount", "monto"])) else { return Err("columns".into()) };
        let (ch, ct, cme, cc, cco) = (col(&["time", "hora"]), col(&["type", "tipo"]), col(&["method", "método", "metodo"]), col(&["category", "categoría", "categoria"]), col(&["concept", "concepto"]));
        let (mut nuevos, mut omitidos) = (0, 0);
        for f in &filas[1..] {
            let g = |c: Option<usize>| c.and_then(|i| f.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();
            let (Some(fecha), Some(mut monto)) = (parse_fecha(&g(Some(cf))), self.moneda.parse(&g(Some(cm)))) else {
                omitidos += 1;
                continue;
            };
            let tipo = g(ct).to_lowercase();
            if (tipo == "out" || tipo == "salida") && monto > 0 {
                monto = -monto;
            }
            let categoria = categoria_desde_texto(&g(cc));
            if monto == 0 || categoria.is_empty() {
                omitidos += 1;
                continue;
            }
            let nuevo = Mov { id: 0, fecha: fecha_str(fecha), hora: g(ch), monto, metodo: Metodo::desde_texto(&g(cme)).unwrap_or_default(), categoria, concepto: g(cco) };
            if self.movimientos.iter().any(|m| (&m.fecha, &m.hora, m.monto, m.metodo, &m.categoria, &m.concepto) == (&nuevo.fecha, &nuevo.hora, nuevo.monto, nuevo.metodo, &nuevo.categoria, &nuevo.concepto)) {
                omitidos += 1;
                continue;
            }
            let id = self.id_nuevo();
            self.movimientos.push(Mov { id, ..nuevo });
            nuevos += 1;
        }
        Ok((nuevos, omitidos))
    }

    pub fn cuentas_csv(&self, i: Idioma) -> String {
        let t = |a, b| i.t(a, b).to_string();
        let mut f = vec![vec![t("Side", "Lado"), t("Party", "Tercero"), t("Concept", "Concepto"), t("Amount", "Monto"), t("Paid", "Pagado"), t("Due", "Vencimiento"), t("Created", "Creado")]];
        for c in &self.cuentas {
            let lado = if c.lado == Lado::Cobrar { t("Receivable", "Por cobrar") } else { t("Payable", "Por pagar") };
            f.push(vec![lado, c.tercero.clone(), c.concepto.clone(), self.moneda.plano(c.monto), self.moneda.plano(c.pagado), c.vencimiento.clone(), c.creado.clone()]);
        }
        csvx::escribir(&f)
    }

    pub fn importar_cuentas(&mut self, texto: &str) -> Result<(usize, usize), String> {
        let filas = csvx::leer(texto);
        let cab = filas.first().ok_or("empty")?;
        let col = |n: &[&str]| cab.iter().position(|c| n.contains(&c.trim().to_lowercase().as_str()));
        let (Some(cl), Some(cp), Some(cm), Some(cv)) = (col(&["side", "lado"]), col(&["party", "tercero"]), col(&["amount", "monto"]), col(&["due", "vencimiento"])) else { return Err("columns".into()) };
        let (cco, cpa) = (col(&["concept", "concepto"]), col(&["paid", "pagado"]));
        let (mut nuevos, mut omitidos) = (0, 0);
        for f in &filas[1..] {
            let g = |c: Option<usize>| c.and_then(|i| f.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();
            let lado = if ["payable", "por pagar", "pagar"].contains(&g(Some(cl)).to_lowercase().as_str()) { Lado::Pagar } else { Lado::Cobrar };
            let (Some(monto), Some(venc)) = (self.moneda.parse(&g(Some(cm))), parse_fecha(&g(Some(cv)))) else {
                omitidos += 1;
                continue;
            };
            let tercero = g(Some(cp));
            let dup = self.cuentas.iter().any(|c| c.lado == lado && c.tercero == tercero && c.concepto == g(cco) && c.monto == monto && c.vencimiento == fecha_str(venc));
            if dup {
                omitidos += 1;
                continue;
            }
            match self.nueva_cuenta(lado, &tercero, &g(cco), monto, &fecha_str(venc), hoy()) {
                Ok(id) => {
                    let pagado = cpa.and_then(|_| self.moneda.parse(&g(cpa))).unwrap_or(0).clamp(0, monto);
                    if let Some(c) = self.cuentas.iter_mut().find(|c| c.id == id) {
                        c.pagado = pagado;
                    }
                    nuevos += 1;
                }
                Err(_) => omitidos += 1,
            }
        }
        Ok((nuevos, omitidos))
    }

    pub fn cierres_csv(&self, i: Idioma) -> String {
        let t = |a, b| i.t(a, b).to_string();
        let mut f = vec![vec![t("Date", "Fecha"), t("Time", "Hora"), t("Opening float", "Base"), t("Total in", "Entradas"), t("Total out", "Salidas"), t("Expected cash", "Efectivo esperado"), t("Counted cash", "Efectivo contado"), t("Difference", "Diferencia"), t("Note", "Nota")]];
        for c in &self.cierres {
            f.push(vec![c.fecha.clone(), c.hora.clone(), self.moneda.plano(c.base), self.moneda.plano(c.entradas), self.moneda.plano(c.salidas), self.moneda.plano(c.esperado), self.moneda.plano(c.contado), self.moneda.plano(c.diferencia), c.nota.clone()]);
        }
        csvx::escribir(&f)
    }

    /// Datos de ejemplo (primer arranque y capturas): hoy abierto con base, ayer y antes ya cerrados.
    pub fn ejemplo(i: Idioma) -> Datos {
        let h = hoy();
        let mut d = Datos { moneda: Moneda::Cop, idioma: Some(i), ..Default::default() };
        let t = |a, b| i.t(a, b).to_string();
        for (atras, base, ventas) in [(2, 200_000, 1_150_000), (1, 200_000, 1_480_000)] {
            let f = fecha_str(h - Duration::days(atras));
            d.abrir(&f, base).unwrap();
            d.registrar(true, ventas, Metodo::Efectivo, "venta", &t("Day sales", "Ventas del día"), (f.clone(), "18:00".into())).unwrap();
            d.registrar(true, 640_000, Metodo::Tarjeta, "venta", "", (f.clone(), "18:05".into())).unwrap();
            d.registrar(false, 180_000, Metodo::Efectivo, "proveedor", "", (f.clone(), "12:30".into())).unwrap();
            let esperado = d.esperado_efectivo(&f);
            d.conteo.insert(clave_denom('b', 50_000), (esperado / 50_000) as u32);
            d.conteo.insert(clave_denom('b', 20_000), ((esperado % 50_000) / 20_000) as u32);
            d.conteo.insert(clave_denom('b', 10_000), ((esperado % 20_000) / 10_000) as u32);
            d.conteo.insert(clave_denom('m', 500), if atras == 1 { 0 } else { 2 });
            d.cerrar(&f, "19:10", if atras == 1 { "" } else { "Short: change given back" }).unwrap();
        }
        let f = fecha_str(h);
        d.abrir(&f, 200_000).unwrap();
        let mov = |d: &mut Datos, e: bool, m: i64, me: Metodo, c: &str, co: &str, hr: &str| d.registrar(e, m, me, c, co, (f.clone(), hr.into())).unwrap();
        mov(&mut d, true, 185_000, Metodo::Efectivo, "venta", &t("Counter sale", "Venta mostrador"), "09:12");
        mov(&mut d, true, 342_000, Metodo::Tarjeta, "venta", "", "10:40");
        mov(&mut d, true, 120_000, Metodo::Transferencia, "cobranza", "Distribuidora Andina", "11:05");
        mov(&mut d, false, 95_000, Metodo::Efectivo, "servicios", &t("Electricity", "Energía"), "11:30");
        mov(&mut d, true, 76_000, Metodo::Efectivo, "venta", "", "12:20");
        mov(&mut d, false, 250_000, Metodo::Efectivo, "inventario", &t("Stock top-up", "Reposición"), "13:45");
        d.nueva_cuenta(Lado::Cobrar, "Distribuidora Andina", &t("Invoice 1042", "Factura 1042"), 1_850_000, &fecha_str(h + Duration::days(2)), h).unwrap();
        d.nueva_cuenta(Lado::Cobrar, "Café La Montaña", &t("Invoice 1038", "Factura 1038"), 640_000, &fecha_str(h - Duration::days(4)), h).unwrap();
        d.nueva_cuenta(Lado::Cobrar, "Hotel Plaza", &t("Catering", "Catering"), 2_400_000, &fecha_str(h + Duration::days(21)), h).unwrap();
        d.nueva_cuenta(Lado::Pagar, "Papelera del Sur", &t("Supplies", "Insumos"), 780_000, &fecha_str(h + Duration::days(3)), h).unwrap();
        d.nueva_cuenta(Lado::Pagar, "Arrendamientos SAS", &t("Rent", "Arriendo"), 1_900_000, &fecha_str(h + Duration::days(9)), h).unwrap();
        // 116.000 esperados: casi cuadrado (falta una moneda de 500)
        d.conteo.insert(clave_denom('b', 50_000), 2);
        d.conteo.insert(clave_denom('b', 10_000), 1);
        d.conteo.insert(clave_denom('b', 5_000), 1);
        d.conteo.insert(clave_denom('m', 1_000), 1);
        d
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn dia(s: &str) -> NaiveDate {
        parse_fecha(s).unwrap()
    }
    fn ah(f: &str) -> (String, String) {
        (f.into(), "10:00".into())
    }
    const H: &str = "2026-12-10";

    fn con_movs() -> Datos {
        let mut d = Datos::default();
        d.registrar(true, 500_000, Metodo::Efectivo, "venta", "", ah(H)).unwrap();
        d.registrar(true, 300_000, Metodo::Tarjeta, "venta", "", ah(H)).unwrap();
        d.registrar(false, 120_000, Metodo::Efectivo, "servicios", "luz", ah(H)).unwrap();
        d.registrar(true, 999, Metodo::Efectivo, "venta", "", ah("2026-12-09")).unwrap();
        d
    }

    #[test]
    fn saldo_de_hoy_entradas_y_salidas() {
        let d = con_movs();
        assert_eq!((d.entradas(H), d.salidas(H), d.saldo(H)), (800_000, 120_000, 680_000));
        assert_eq!(d.saldo("2026-12-09"), 999, "solo cuenta el día pedido");
    }

    #[test]
    fn registrar_valida_como_el_original() {
        let mut d = Datos::default();
        assert_eq!(d.registrar(true, 0, Metodo::Efectivo, "venta", "", ah(H)), Err(Err::Monto));
        assert_eq!(d.registrar(true, -5, Metodo::Efectivo, "venta", "", ah(H)), Err(Err::Monto));
        assert_eq!(d.registrar(true, 5, Metodo::Efectivo, " ", "", ah(H)), Err(Err::SinCategoria));
        assert!(d.registrar(false, 5, Metodo::Efectivo, "nomina", "", ah(H)).is_ok());
        assert_eq!(d.movimientos[0].monto, -5, "las salidas se guardan negativas");
    }

    #[test]
    fn proyectado_es_saldo_entre_dia_por_30() {
        assert_eq!(proyectado(100_000, 1), 3_000_000);
        assert_eq!(proyectado(100_000, 10), 300_000);
        assert_eq!(proyectado(-90_000, 3), -900_000);
        assert_eq!(proyectado(5, 0), 150, "día 0 no divide por cero");
    }

    #[test]
    fn alerta_baja_si_saldo_menor_al_limite() {
        let mut d = Datos::default();
        d.config.alerta_sobregiro = 1000;
        assert!(d.alerta_baja(999));
        assert!(!d.alerta_baja(1000));
        assert!(d.alerta_baja(-1));
    }

    #[test]
    fn arqueo_billetes_y_monedas_colombianos() {
        let mut c = BTreeMap::new();
        c.insert(clave_denom('b', 100_000), 2);
        c.insert(clave_denom('b', 2_000), 3);
        c.insert(clave_denom('m', 500), 4);
        c.insert(clave_denom('m', 50), 10);
        assert_eq!(Datos::total_conteo(&c, Moneda::Cop), 200_000 + 6_000 + 2_000 + 500);
        assert_eq!(Datos::total_conteo(&BTreeMap::new(), Moneda::Cop), 0);
        assert!(denominaciones(Moneda::Cop).contains(&('b', 50_000)) && denominaciones(Moneda::Cop).contains(&('m', 50)));
    }

    #[test]
    fn diferencia_es_fisico_menos_sistema() {
        // Caso del original: sin base y todo en efectivo, diferencia = conteo - suma de movimientos.
        let mut d = Datos::default();
        d.registrar(true, 100_000, Metodo::Efectivo, "venta", "", ah(H)).unwrap();
        d.registrar(false, 20_000, Metodo::Efectivo, "servicios", "", ah(H)).unwrap();
        d.conteo.insert(clave_denom('b', 20_000), 4); // 80.000 = cuadrado
        let c = d.cerrar(H, "20:00", "").unwrap();
        assert_eq!((c.esperado, c.contado, c.diferencia), (80_000, 80_000, 0));
        d.reabrir(H);
        d.conteo.insert(clave_denom('b', 20_000), 5); // 100.000 = sobrante de 20.000
        assert_eq!(d.cerrar(H, "20:00", "").unwrap().diferencia, 20_000);
        d.reabrir(H);
        d.conteo.insert(clave_denom('b', 20_000), 1); // 20.000 = faltante de 60.000
        assert_eq!(d.cerrar(H, "20:00", "").unwrap().diferencia, -60_000);
    }

    #[test]
    fn la_base_y_los_metodos_cuentan_en_el_efectivo_esperado() {
        let mut d = con_movs();
        d.abrir(H, 150_000).unwrap();
        // base 150.000 + 500.000 efectivo - 120.000 efectivo; la tarjeta no entra al cajón
        assert_eq!(d.esperado_efectivo(H), 530_000);
        let pm = d.por_metodo(H);
        assert_eq!(pm[1], (Metodo::Tarjeta, 300_000, 0));
        assert_eq!(d.abrir(H, -1), Err(Err::Monto));
    }

    #[test]
    fn cierre_bloquea_el_dia_y_se_puede_reabrir() {
        let mut d = con_movs();
        d.cerrar(H, "20:00", " nota ").unwrap();
        assert_eq!(d.cierres[0].nota, "nota");
        assert_eq!(d.cerrar(H, "20:01", ""), Err(Err::YaCerrado));
        assert_eq!(d.registrar(true, 1, Metodo::Efectivo, "venta", "", ah(H)), Err(Err::DiaCerrado));
        let id = d.movimientos[0].id;
        assert_eq!(d.eliminar_mov(id), Err(Err::DiaCerrado));
        d.reabrir(H);
        assert!(d.eliminar_mov(id).is_ok());
    }

    #[test]
    fn ticket_promedio_de_ventas_del_mes() {
        let mut d = Datos::default();
        d.registrar(true, 100, Metodo::Efectivo, "venta", "", ah("2026-12-01")).unwrap();
        d.registrar(true, 300, Metodo::Tarjeta, "venta", "", ah("2026-12-02")).unwrap();
        d.registrar(true, 9_999, Metodo::Efectivo, "cobranza", "", ah("2026-12-02")).unwrap();
        d.registrar(true, 5_000, Metodo::Efectivo, "venta", "", ah("2026-11-30")).unwrap();
        assert_eq!(d.ticket_promedio("2026-12"), 200);
        assert_eq!(d.ticket_promedio("2025-01"), 0);
    }

    #[test]
    fn presupuesto_por_rubro_y_bandas() {
        let mut d = Datos::default();
        d.config.rubros = vec![Rubro { nombre: "Servicios".into(), asignado: 1000 }, Rubro { nombre: "Nomina".into(), asignado: 0 }, Rubro { nombre: "Otros".into(), asignado: 100 }];
        d.registrar(false, 850, Metodo::Efectivo, "servicios", "", ah("2026-12-03")).unwrap();
        d.registrar(false, 150, Metodo::Efectivo, "otros_egr", "", ah("2026-12-04")).unwrap();
        d.registrar(true, 999, Metodo::Efectivo, "servicios", "", ah("2026-12-04")).unwrap(); // las entradas no cuentan
        d.registrar(false, 1, Metodo::Efectivo, "servicios", "", ah("2026-11-04")).unwrap(); // otro mes
        let p = d.presupuesto("2026-12");
        assert_eq!((p[0].ejecutado, p[0].pct), (850, 85));
        assert_eq!(p[1].pct, 0, "asignado 0 no divide");
        assert_eq!((p[2].ejecutado, p[2].pct), (150, 150));
        assert_eq!((banda(80), banda(81), banda(100), banda(101)), (Banda::Ok, Banda::Atencion, Banda::Atencion, Banda::Excedido));
    }

    #[test]
    fn cuentas_abonos_y_totales() {
        let mut d = Datos::default();
        let hoy = dia(H);
        let id = d.nueva_cuenta(Lado::Cobrar, "Ana", "Factura", 1_000_000, "2026-12-12", hoy).unwrap();
        d.nueva_cuenta(Lado::Pagar, "Prov", "", 400_000, "2026-12-20", hoy).unwrap();
        assert_eq!(d.nueva_cuenta(Lado::Cobrar, "", "", 5, "2026-12-12", hoy), Err(Err::Tercero));
        assert_eq!(d.nueva_cuenta(Lado::Cobrar, "X", "", 0, "2026-12-12", hoy), Err(Err::Monto));
        assert_eq!(d.nueva_cuenta(Lado::Cobrar, "X", "", 5, "12/12/2026", hoy), Err(Err::Fecha));
        assert_eq!((d.total_pendiente(Lado::Cobrar), d.total_pendiente(Lado::Pagar)), (1_000_000, 400_000));
        assert_eq!(d.abonar(id, 2_000_000, None, ah(H)), Err(Err::Excede { saldo: 1_000_000 }));
        let r = d.abonar(id, 300_000, Some(Metodo::Transferencia), ah(H)).unwrap();
        assert_eq!(r, Abonado { saldo: 700_000, en_caja: true });
        assert_eq!(d.movimientos[0].categoria, "cobranza");
        assert_eq!(d.movimientos[0].monto, 300_000);
        d.abonar(id, 700_000, None, ah(H)).unwrap();
        assert!(d.cuentas[0].pagada());
        assert_eq!(d.total_pendiente(Lado::Cobrar), 0, "las pagadas no cuentan");
        // pagar a un proveedor es una salida
        d.abonar(d.cuentas[1].id, 100_000, Some(Metodo::Efectivo), ah(H)).unwrap();
        assert_eq!(d.movimientos[1].monto, -100_000);
        // si el día está cerrado, el abono queda pero no pasa por la caja
        d.cerrar(H, "20:00", "").unwrap();
        let r = d.abonar(d.cuentas[1].id, 50_000, Some(Metodo::Efectivo), ah(H)).unwrap();
        assert!(!r.en_caja);
    }

    #[test]
    fn estados_vencimientos_y_flujo_a_7_dias() {
        let mut d = Datos::default();
        let hoy = dia(H);
        d.nueva_cuenta(Lado::Cobrar, "Vencida", "", 100, "2026-12-07", hoy).unwrap();
        d.nueva_cuenta(Lado::Cobrar, "Hoy", "", 200, "2026-12-10", hoy).unwrap();
        d.nueva_cuenta(Lado::Pagar, "En 3 días", "", 50, "2026-12-13", hoy).unwrap();
        d.nueva_cuenta(Lado::Cobrar, "Lejos", "", 7, "2027-01-30", hoy).unwrap();
        let est: Vec<EstadoCuenta> = d.cuentas.iter().map(|c| d.estado_cuenta(c, hoy)).collect();
        assert_eq!(est, vec![EstadoCuenta::Vencida, EstadoCuenta::Proxima(0), EstadoCuenta::Proxima(3), EstadoCuenta::Normal]);
        let prox: Vec<&str> = d.vencimientos_proximos(hoy).iter().map(|(c, _)| c.tercero.as_str()).collect();
        assert_eq!(prox, vec!["Hoy", "En 3 días"], "la vencida no es próxima");
        let f = d.flujo_7(hoy);
        assert_eq!(f.len(), 7);
        assert_eq!(f[0].1, 300, "hoy: vencida + de hoy");
        assert_eq!(f[3].1, 250, "el día 13 ya resta el pago");
        assert_eq!(f[6].1, 250, "lo que vence después de la semana no entra");
    }

    #[test]
    fn csv_de_movimientos_y_cuentas_ida_y_vuelta_sin_duplicar() {
        let mut d = con_movs();
        d.nueva_cuenta(Lado::Pagar, "Prov; SAS", "Insumos \"x\"", 42_000, "2026-12-20", dia(H)).unwrap();
        d.cuentas[0].pagado = 2_000;
        let (csv_m, csv_c) = (d.movimientos_csv(Idioma::Es), d.cuentas_csv(Idioma::En));
        let mut o = Datos::default();
        assert_eq!(o.importar_movimientos(&csv_m), Ok((4, 0)));
        assert_eq!(o.importar_movimientos(&csv_m), Ok((0, 4)), "reimportar no duplica");
        assert_eq!(o.saldo(H), d.saldo(H));
        assert_eq!(o.movimientos[2].monto, -120_000);
        assert_eq!(o.movimientos[2].metodo, Metodo::Efectivo);
        assert_eq!(o.importar_cuentas(&csv_c), Ok((1, 0)));
        assert_eq!((o.cuentas[0].tercero.as_str(), o.cuentas[0].pagado, o.cuentas[0].lado), ("Prov; SAS", 2_000, Lado::Pagar));
        assert!(o.importar_movimientos("x;y\n1;2").is_err());
    }

    #[test]
    fn ejemplo_es_coherente() {
        let d = Datos::ejemplo(Idioma::En);
        let f = fecha_str(hoy());
        assert_eq!(d.cierres.len(), 2);
        assert!(d.cierre(&f).is_none() && d.apertura(&f) == Some(200_000));
        assert_eq!(d.cierres.iter().map(|c| c.diferencia).collect::<Vec<_>>().len(), 2);
    }
}
