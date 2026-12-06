# ADR 0001 · Uma única simulação compartilhada pelos dois frontends

**Status:** aceito (formaliza D-01 e D-02).

## Contexto

O Fazendinha tem dois jogos sobre o mesmo mundo:

* o **jogo 2D** no navegador: `web/app.js` carrega `web/fazendinha.wasm` (crate raiz
  `fazendinha_wasm`) e chama as funções `extern "C"` de `src/wasm_api.rs`;
* o **app HD-2D** em Bevy (`crates/cozy_hd2d`), nativo e WebGPU, que depende da crate raiz como
  biblioteca (`fazendinha_wasm = { path = "../.." }`).

Todas as regras — relógio, energia, plantio, animais, pesca, mina, lojas, amizade, progressão,
saves — estão no struct `Game` (`src/world/mod.rs`) e nos `impl Game` espalhados por domínio
(`src/world/*.rs`, `src/commands.rs`, `src/mine.rs`, `src/progression.rs`, `src/cooking.rs`,
`src/save.rs`).

## Problema

Com dois frontends, é tentador reimplementar regras "do jeito do Bevy" no HD-2D (por exemplo,
decidir colisão pela malha 3D ou validar uma compra na UI). Cada regra duplicada é uma chance de os
dois jogos divergirem — e de um save de um quebrar no outro.

## Alternativas consideradas

1. **Reescrever a simulação como ECS no HD-2D** (componentes `Crop`, `Animal`, sistemas por regra) e
   manter o 2D separado. Descartada: duas implementações de cada regra.
2. **Um núcleo compartilhado só para dados** (structs) com regras em cada frontend. Descartada: as
   regras são justamente o que precisa ser igual.
3. **Uma simulação única com API pública de comandos e consultas** (escolhida).

## Decisão

`Game` é a fonte da verdade. Os frontends só:

* **enviam intenções** por métodos públicos (`Game::click_world`, `press_interact`,
  `press_action`, `shop_buy_item`, `unlock_node`, `cook_recipe`, …; ver `src/commands.rs`) e pelo
  campo `input_mask` (direções pressionadas);
* **leem estado** para desenhar (`Game::map`, `get_tile`, `is_solid`, `click_target`,
  `npc_at_click`, `animal_at_click`, campos públicos);
* **avançam o tempo** com `Game::tick(dt)`.

A cena 3D é escolhida a partir do `Game` (`SceneKey::of(&game)`), nunca o contrário.

## Justificativa

Uma regra só existe num lugar e é testada uma vez (`cargo test` na crate raiz). Saves `FAZ1` são
idênticos nos dois jogos porque são produzidos pelo mesmo código. O exemplo mais recente: o teste de
acerto de clique existia em `click_world` e numa cópia em `crates/cozy_hd2d/src/sim.rs`
("Mirrors click_world"); hoje os dois usam `Game::npc_at_click`/`animal_at_click`.

## Consequências positivas

* Paridade de regras entre 2D e HD-2D sem esforço extra.
* A simulação compila para `wasm32-unknown-unknown` sem nenhuma dependência externa
  (`Cargo.toml` da raiz não tem `[dependencies]`), o que mantém o módulo do jogo 2D pequeno.
* Testes de regra rodam sem janela, sem GPU e sem Bevy.

## Consequências negativas

* O HD-2D precisa observar mudanças comparando estado (assinaturas por hash, diferenças de
  inventário, fila de SFX) em vez de receber eventos tipados (ver D-22 e ADR 0002).
* A API de `Game` é ampla e com muitos campos públicos; mudar um campo afeta os dois frontends.
* Recursos exclusivos de um frontend (por exemplo a animação do impacto da ferramenta) precisam
  ser derivados do estado existente sem alterar o `Game`.

## Quando reconsiderar

* Se um dos frontends for abandonado, a separação continua útil, mas a API pode encolher.
* Se a simulação precisar de eventos de domínio ricos (Living Ecosystem, Production Chains), vale
  introduzir uma fila de eventos tipada **dentro** do `Game` (ainda única), em vez de deduzir
  eventos por comparação no HD-2D.
