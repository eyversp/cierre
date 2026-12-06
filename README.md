<p align="center"><img src="assets/icon.png" width="96" alt="Cierre"></p>

# Cierre

[Website](https://eyversp.github.io/cierre/) · [Download](https://github.com/eyversp/cierre/releases/latest) · [Leer en español](README-ES.md)

Cierre is a free Windows app to reconcile the cash register. You set the opening float, record entries and exits by payment method, count the banknotes and coins in the drawer and close the day with the surplus or shortage. It works offline and stores everything on your computer.

It does not issue invoices, it is not a point of sale and it is not accounting software; it only reconciles the cash register.

![Register](assets/web/caja-claro-en.png)
![Count and close](assets/web/cierre-oscuro-en.png)

## How it works

Expected cash is the opening float plus cash in minus cash out. The difference is the counted cash minus the expected cash: positive is a surplus, negative a shortage. Card and transfers are recorded but are not counted as cash in the drawer. A closed day is locked and can be reopened from the history.

## Features

- Opening float and quick entry of movements by cash, card, transfer or other, with category and concept.
- Banknote and coin count by denomination; the set follows the selected currency.
- Closing with surplus or shortage and an optional note, plus a history of closings.
- Receivables and payables with due dates and partial payments.
- Monthly budget by category and a seven-day cash-flow forecast.
- CSV export and import (movements, accounts, closings) for Excel and JSON backup with confirmation; drop a `.csv` on the window to import movements.
- Money is stored as integers: COP, USD, EUR or MXN. English and Spanish, light and dark themes.

## Why Cierre

Cash reconciliation usually comes bundled with a point of sale. Square's cash drawer tools [need the Cash Management add-on](https://squareup.com/help/us/en/article/8344-start-and-end-a-cash-drawer-session), and Alegra POS [lists shift closing in paid plans](https://blog.alegra.com/mexico/sistema-pos-mexico/). Cierre does only the reconciliation, needs no account and keeps the data local. The comparison is on the [website](https://eyversp.github.io/cierre/#why).

## Privacy and data

Cierre never connects to the internet. Data lives in `%APPDATA%\cierre\datos.json`. Nothing else is written.

## Run locally

Download the zip from the [latest release](https://github.com/eyversp/cierre/releases/latest), unzip it and open `cierre.exe`. To build from source, run `start.bat` or `cargo run --release` (Rust stable).

## Build and test

```
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## License

MIT. See [LICENSE](LICENSE).
