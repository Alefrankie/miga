# Miga

Miga enseña qué ocupa tu disco en Windows y te dice, elemento por elemento, qué puedes quitar con tranquilidad, qué conviene revisar y qué es mejor conservar.

*Miga is a disk space explorer for Windows that explains what is safe to remove and why. The interface is in Spanish; issues and pull requests are welcome in Spanish or English.*

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mapa-oscuro.png">
  <img alt="Mapa de una carpeta: cada bloque es un archivo, con su tamaño, y un panel explica el veredicto" src="docs/mapa-claro.png">
</picture>

## Qué hace

- **Mapa proporcional.** Cada bloque ocupa lo que ocupa en el disco, y el mapa se va armando mientras se analiza.
- **Un veredicto con motivo.** «Revisar» o «No marcado para eliminar», siempre con la explicación. Tú decides qué marcas.
- **Duplicados de verdad.** Los compara byte a byte, no solo por nombre o tamaño.
- **Protege lo importante.** Reconoce las carpetas de Windows, los programas instalados y los archivos en uso.
- **Nunca borra para siempre.** Solo mueve a la Papelera de Windows, siempre pregunta antes y puedes deshacerlo.
- **Cuatro preguntas más.** Qué ha crecido desde la última vez, qué lleva años sin cambios, qué quitar si te faltan 20 GiB y dónde está lo que buscas.

Miga no envía nada a internet. En `%LOCALAPPDATA%\Miga` guarda sus ajustes, los tamaños de las carpetas que analizas, lo que has marcado y la lista de lo que has movido.

## Probarla

De momento no hay instalador: se compila con [Rust](https://rustup.rs) estable y las herramientas de C++ de Visual Studio (Build Tools).

```powershell
git clone https://github.com/Alefrankie/miga
cd miga
cargo run --release -p miga
```

También puedes abrirla directamente en una carpeta: `miga.exe C:\ruta\de\la\carpeta`.

## Cómo está hecha

| Parte | Qué contiene |
| --- | --- |
| `crates/miga-scan` | Lectura del disco en paralelo y búsqueda de duplicados |
| `crates/miga-model` | Árbol de carpetas, reglas de protección y reparto del mapa |
| `crates/miga-app` | Interfaz, con [GPUI](https://www.gpui.rs) |
| `crates/miga-platform` | Llamadas a Windows; el único lugar con `unsafe` |

[PRODUCT.md](PRODUCT.md) explica para quién es Miga y qué no debe perder.

## Contribuir

Los errores, las ideas y los cambios son bienvenidos. Empieza por [CONTRIBUTING.md](CONTRIBUTING.md). Si encuentras un fallo de seguridad o una forma de perder archivos, sigue [SECURITY.md](SECURITY.md).

## Licencia

[MIT](LICENSE). Los componentes de terceros están en [NOTICE.md](NOTICE.md).
