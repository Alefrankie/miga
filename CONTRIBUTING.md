# Contribuir a Miga

Gracias por echar una mano. Puedes escribir en español o en inglés.

## Antes de empezar

- **Un error:** abre un issue con los pasos para repetirlo.
- **Una idea o un cambio grande:** abre un issue primero, así lo hablamos antes de que le dediques tiempo.
- **Un arreglo pequeño:** envía el pull request directamente.

Lee [PRODUCT.md](PRODUCT.md): dice qué es Miga y qué no debe perder. Lo más importante es que **las reglas de protección no se debilitan**. Ante la duda, Miga conserva.

## Preparar el entorno

Necesitas Windows, [Rust](https://rustup.rs) estable y las herramientas de C++ de Visual Studio (Build Tools).

```powershell
cargo run --release -p miga
```

Usa datos de prueba. Con `MIGA_DATA` tus ajustes y tus carpetas recientes quedan aparte:

```powershell
$env:MIGA_DATA = "$env:TEMP\miga-pruebas"
cargo run --release -p miga -- C:\ruta\de\prueba
```

Mover elementos en esa sesión los lleva igualmente a tu Papelera real.

## Antes de enviar un pull request

```powershell
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

- Un cambio por pull request.
- Si arreglas un error, añade una prueba que falle sin el arreglo.
- Si cambias la interfaz, incluye capturas en tema claro y oscuro, y comprueba que se maneja con el teclado.
- Si dices que algo va más rápido, incluye las medidas de antes y después.
- El código `unsafe` solo puede estar en `crates/miga-platform`, con un comentario `SAFETY` en cada bloque.
- Los textos de la app van en español sencillo. Los comentarios del código y los commits, en inglés.

El título sigue el formato `tipo: descripción`, en inglés. Por ejemplo: `fix: empty folders say so`. Tipos: `feat`, `fix`, `perf`, `docs`, `refactor`, `test` y `chore`.

Al contribuir aceptas que tu aportación se publique con la licencia [MIT](LICENSE) y seguir el [código de conducta](CODE_OF_CONDUCT.md).
