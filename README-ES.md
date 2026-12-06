<p align="center"><img src="assets/icon.png" width="96" alt="Cierre"></p>

# Cierre

[Web](https://eyversp.github.io/cierre/es/) · [Descargar](https://github.com/eyversp/cierre/releases/latest) · [Read in English](README.md)

Cierre es una app gratuita para Windows para cuadrar la caja. Defines la base de apertura, registras entradas y salidas por método de pago, cuentas los billetes y monedas del cajón y cierras el día con el sobrante o faltante. Funciona sin conexión y guarda todo en tu equipo.

No emite facturas, no es un punto de venta ni un software contable; solo cuadra la caja.

![Caja](assets/web/caja-claro-es.png)
![Conteo y cierre](assets/web/cierre-oscuro-es.png)

## Cómo funciona

El efectivo esperado es la base de apertura más las entradas menos las salidas en efectivo. La diferencia es el efectivo contado menos el esperado: positiva es sobrante, negativa es faltante. La tarjeta y las transferencias se registran, pero no cuentan como efectivo en el cajón. Un día cerrado queda bloqueado y se puede reabrir desde el historial.

## Funciones

- Base de apertura y registro rápido de movimientos por efectivo, tarjeta, transferencia u otro, con categoría y concepto.
- Conteo de billetes y monedas por denominación; el juego sigue la moneda elegida.
- Cierre con sobrante o faltante y nota opcional, más un historial de cierres.
- Cuentas por cobrar y por pagar con vencimientos y abonos parciales.
- Presupuesto mensual por categoría y flujo de caja a siete días.
- Exportar e importar CSV (movimientos, cuentas, cierres) para Excel y copia JSON con confirmación; suelta un `.csv` en la ventana para importar movimientos.
- El dinero se guarda en enteros: COP, USD, EUR o MXN. Español e inglés, tema claro y oscuro.

## Por qué Cierre

El cuadre de caja suele venir dentro de un punto de venta. Las herramientas de cajón de Square [necesitan el complemento Cash Management](https://squareup.com/help/us/en/article/8344-start-and-end-a-cash-drawer-session) y Alegra POS [incluye el cierre de turno en planes de pago](https://blog.alegra.com/mexico/sistema-pos-mexico/). Cierre hace solo el cuadre, no pide cuenta y guarda los datos en local. La comparativa está en la [web](https://eyversp.github.io/cierre/es/#why).

## Privacidad y datos

Cierre nunca se conecta a internet. Los datos están en `%APPDATA%\cierre\datos.json`. No escribe nada más.

## Ejecutar en local

Baja el zip de la [última versión](https://github.com/eyversp/cierre/releases/latest), descomprímelo y abre `cierre.exe`. Para compilar desde el código, usa `start.bat` o `cargo run --release` (Rust estable).

## Compilar y probar

```
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## Licencia

MIT. Consulta [LICENSE](LICENSE).
