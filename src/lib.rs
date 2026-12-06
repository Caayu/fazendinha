//! Raiz da crate `fazendinha_wasm`: o núcleo de simulação do Fazendinha Vale Verde.
//!
//! A crate é compilada de dois jeitos (`crate-type = ["cdylib", "rlib"]` no `Cargo.toml`):
//!
//! * como **módulo WebAssembly** (`cdylib`) para o jogo 2D no navegador: o JavaScript de `web/`
//!   chama as funções `extern "C"` de `wasm_api` e mostra o framebuffer desenhado por `render`;
//! * como **biblioteca Rust** (`rlib`) usada pelo app HD-2D em Bevy (`crates/cozy_hd2d`), que
//!   guarda a sua própria instância de `Game` e desenha o mesmo mundo em 3D.
//!
//! Nos dois casos a fonte da verdade é `world::Game`: todo o estado do jogo e todas as regras
//! moram aqui, e os frontends só traduzem entrada e desenham o resultado. Os métodos de `Game`
//! ficam espalhados em vários blocos `impl Game`, um por domínio (Rust permite quantos blocos
//! `impl` se quiser para o mesmo tipo, em módulos diferentes da mesma crate).
//!
//! Mapa dos módulos, numa ordem sugerida de leitura:
//!
//! 1. `types` — vocabulário do domínio: ids de item, culturas, peixes, mapas, estações, clima,
//!    mochila, animais, partículas e o estado da pesca;
//! 2. `tiles` — o que cada número guardado nos grids de mapa significa;
//! 3. `world` — a struct `Game` e seus métodos por domínio (relógio, movimento, lavoura, pesca,
//!    animais, moradores, calendário, mapas);
//! 4. `traffic` — regras de espaço compartilhado: zonas de passagem livre, dar passagem e o
//!    passeio determinístico dos animais;
//! 5. `npcs`, `cooking`, `progression`, `mine` — moradores e romance, culinária e bônus de
//!    comida, XP/habilidades/estruturas/decorações, e a mina procedural;
//! 6. `commands` — comandos do jogador compartilhados pelos dois frontends;
//! 7. `save` — o formato de save `FAZ1` (texto, uma linha por seção);
//! 8. `render` e `hd2d_sprites` — o renderizador 2D por software e os sprites que o HD-2D
//!    reaproveita das mesmas rotinas de pixel art;
//! 9. `wasm_api` — a fronteira C exportada para o navegador.

pub mod commands;
pub mod npcs;
pub mod cooking;
pub mod hd2d_sprites;
pub mod mine;
pub mod progression;
pub mod render;
pub mod save;
pub mod tiles;
pub mod traffic;
pub mod types;
pub mod world;
pub mod wasm_api;

// Atalhos na raiz da crate para as duas tabelas de preço das lojas: deixam disponível o caminho
// curto `fazendinha_wasm::item_buy_price`. O app HD-2D hoje importa direto de `commands`.
pub use commands::{item_buy_price, tool_upgrade_cost};
