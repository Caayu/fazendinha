# Handoff — Cozy HD-2D, mundo completo

Branch: `feat/cozy-hd2d-full-world` (a partir de `experiment/cozy-hd2d` @ `619b008`).
Nada foi enviado (`push`), mesclado ou publicado. A `main` não foi tocada.

## Como rodar

Desktop (Windows, a partir de `crates/cozy_hd2d`):

```powershell
cargo run --release
```

Saves reais ficam em `%APPDATA%\FazendinhaValeVerde\hd2d`. Para testar sem tocar neles:

```powershell
cargo run --release -- --save-dir C:\temp\hd2d-teste
```

Navegador (WebGPU — Chrome/Edge recentes), a partir de `crates/cozy_hd2d`:

```powershell
cargo build --release --target wasm32-unknown-unknown
```

```powershell
wasm-bindgen --target web --out-name cozy_hd2d --out-dir web/pkg --no-typescript target/wasm32-unknown-unknown/release/fazendinha_cozy_hd2d.wasm
```

```powershell
node serve-web.mjs 8090
```

e abrir `http://localhost:8090/`. (`build-web.ps1` faz os dois primeiros passos, mas aborta no
Windows PowerShell 5.1 porque o `cargo` escreve progresso no stderr — NEXT_TASKS #10.)

Ao abrir, o jogo prepara os gráficos atrás do painel “Preparando os gráficos” (cerca de 1,5 s no
desktop; no navegador, ver PERFORMANCE.md) e só então mostra o título. `--no-warmup` (desktop) ou
`?warmup=0` (navegador) pulam essa etapa — só para comparar; o jogo volta a engasgar nos
primeiros quadros.

Verificações automáticas:

```powershell
cargo test
```

(na raiz: núcleo; em `crates/cozy_hd2d`: cenas, mina, saves, UI)

```powershell
npm test
```

(na raiz: o jogo 2D sobre `web/fazendinha.wasm`, reconstruído com `npm run build`)

```powershell
cargo run --release -- --journey target/journey --width 1600 --height 900
```

(jornada de 58 passos por toques, arrastes e teclas; relatório em `target/journey/journey.json`)

```powershell
cargo run --release -- --benchmark target/bench.json --width 2560 --height 1440 --bench-seconds 10
```

```powershell
cargo run --release -- --benchmark target/soak.json --soak-seconds 600
```

(soak de transições; o JSON traz as sondas de entidades e assets a cada 30 s)

Arte (upgrade visual, ver VISUAL_UPGRADE.md):

```powershell
cargo run --release -- --sprite-sheet target/sheets
```

(folhas de sprite em PNG: fazendeiro por clipe e direção, moradores, animais, culturas)

```powershell
cargo run --release -- --capture target/visual/depois --width 1600 --height 900
```

(tour de 62 capturas, com closes 51–61 do fazendeiro usando cada ferramenta, animais e moradores)

Vídeos (estabilização, D-31) — grava os quadros e depois gera os MP4 com o codificador do
Windows:

```powershell
cargo run --release -- --record target/record --width 1280 --height 720
```

```powershell
powershell -ExecutionPolicy Bypass -File ..\..\tools\encode-clips.ps1 -Frames target\record -Out target\videos
```

(15 clipes: enxada, regador, machado, picareta, foice, pesca, colheita, ordenha, carinho, duas
portas com animais e as 4 estações; cada pasta tem `events.csv` e a gravação tem `summary.txt`)

## Para estudar ou mudar o código

* Comece por [`docs/learning/00-START-HERE.md`](../learning/00-START-HERE.md): 17 capítulos que
  explicam o projeto a partir do código real (laço de jogo, Rust, ECS, simulação, colisão,
  animação, renderização, matemática, shaders, geração procedural, memória, saves, WebAssembly,
  sistemas de jogo e padrões).
* Decisões estruturais, com alternativas e quando reconsiderar: [`docs/adr/`](../adr/README.md).
* Achados da auditoria: BUG_REGISTRY.md, AUD-01 a AUD-25, com o estado de cada um e as decisões
  de regra pendentes (D-1 a D-9).
* Verificação rápida antes de cada commit (na raiz; o CI `quality.yml` roda o mesmo, sem publicar):

```powershell
npm run check:docs
```

```powershell
npm run check:rust
```

* Testes dourados: dividir ou reorganizar `draw_tile`, `Game::render`, `build_maps` ou
  `scene::farm::build` não pode mudar o hash em `src/render/golden_tests.rs` nem em
  `farm_scene_output_is_unchanged`. Se a arte mudar de propósito, confira jogando e atualize a
  constante com o valor que a falha mostra.
* Prova de que uma mudança só mexeu em comentários (ou trocou números por constantes novas), na raiz:

```powershell
node tools/verify-comment-only.mjs
```

```powershell
node tools/verify-comment-only.mjs --base HEAD~1 --consts src/tiles.rs src/world/actions.rs
```

* Cobertura da documentação (por tipo de item; arquivos e funções grandes em linhas de código):

```powershell
node tools/doc-coverage.mjs
```

## Controles

W/A/S/D ou setas andam · clique esquerdo/toque usa o item no tile da retícula · clique direito ou
E interage · Espaço age/fecha resumo e diálogo/recolhe a linha · 1–0 e roda escolhem o item ·
I Mochila · H Habilidades · B Decorar · C Cozinha · R Moradores · M Mapa · G Mina · Esc fecha/pausa ·
F2 esconde o HUD · F3 overlay de desempenho.

## Roteiro sugerido para a validação manual

A aprovação final é sua, jogando. Pontos que a automação **não** substitui:

1. **Sensação de controle**: andar em diagonal, encostar em cercas/moradores, clicar em tiles a 2
   de distância, usar a vara (alcance 4) — a retícula deve sempre mostrar o tile afetado.
2. **Leitura visual**: cada um dos 11 mapas de dia, à noite e com chuva; os 4 biomas da mina
   (andares 1, 30, 60, 90); as 4 estações na Fazenda e na Vila.
3. **Pesca** com mouse (segurar botão) e com teclado (segurar Espaço).
4. **Saves**: criar, sair pelo X da janela, reabrir e “Continuar”; no navegador, fechar a aba
   no meio do dia e reabrir (deve voltar no ponto em que estava, com no máximo 1 s de diferença).
5. **Importar saves do 2D** no navegador (título → “Importar saves do jogo 2D”) com uma fazenda
   sua *copiada* — o original não é alterado, mas faça uma cópia antes por segurança.
6. **Janela**: redimensionar, maximizar e mudar de monitor; a UI se ajusta (0,62×–2,2×).
7. **Hardware modesto**: só a RX 7700 XT foi medida. Se tiver um notebook/GPU integrada, rode o
   benchmark acima e me envie o `bench.json`.
8. **Seu navegador**: a validação web automática usou o Chromium do painel do app Claude. Abra
   também no Chrome ou Edge que você usa (`http://localhost:8090/`); `?bench=1` mede o
   desempenho, e o resultado sai em `window.__hd2dModule.hd2d_bench_json()` no console.
9. **Sessão longa**: jogar 1 h ou mais com o overlay F3 ligado e olhar a memória no Gerenciador de
   Tarefas (OPEN-04 só foi medido em sessões de 5–10 min).
10. **Novidades desta rodada**: numa tela de toque (ou no navegador do celular/tablet), arrastar a
    lista de uma loja deve rolar sem comprar, e um toque simples deve comprar; no navegador,
    título → “Importar save (.faz)” abre o seletor de arquivos (a escolha do arquivo só foi
    simulada na automação); a tela “Preparando os gráficos” ao abrir — veja se o tempo dela é
    aceitável para você (no Chrome levou ~8 s; `?warmup=0` desliga para comparar).
11. **Quadros de ~1 s no navegador (OBS-02)**: com a janela do Chrome em primeiro plano, rode
    `?bench=1` e veja se `after_warmup_stutters_over_50ms` fica em 0.

12. **Upgrade visual (VISUAL_UPGRADE.md)**: olhar de perto o fazendeiro usando enxada, machado,
    picareta, foice, regador e vara nas 4 direções (o braço e a ferramenta devem se mover; a
    terra só muda no golpe); fazer carinho, ordenhar e tosquiar; ver os moradores andando; as
    árvores, o celeiro, o galinheiro e o lago; as partículas de cada estação e da chuva. Dizer o
    que ainda parece "de protótipo".

## Roteiro de aprovação da estabilização

Cada item tem o vídeo correspondente em `evidence/stabilization/videos/` para comparar com o que
você vê jogando. Marque o que não estiver de acordo.

1. **Galinheiro com galinhas na porta** (vídeo `10_…`): entre no galinheiro com uma galinha
   parada na frente da porta e saia com galinhas perto da saída. Esperado: ela dá um passo de
   lado em menos de um segundo, você não atravessa nenhuma, ninguém “salta” de lugar.
2. **Celeiro com vaca e ovelha** (vídeo `11_…`): o mesmo no celeiro e no portão do pasto.
3. **Moradores**: fique parado colado na porta do Armazém quando a Karen vier entrando. Esperado:
   ela não fica parada na porta esperando por você; se você andar contra ela, ela dá passagem.
   Na ponte, o mesmo com quem vier no sentido contrário. (Isso também mudou no jogo 2D.)
4. **Ferramentas nas 4 direções** (vídeos `01`–`05`): enxada, regador, machado, picareta e foice
   para cima, baixo, esquerda e direita. Esperado: um golpe por aperto, a terra/o obstáculo muda
   no momento do golpe, a barra de energia desce uma vez por golpe (e nada quando o golpe é no
   vazio).
5. **Apertar rápido**: aperte Espaço 3 vezes seguidas o mais rápido que puder com a enxada em
   grama. Esperado: 3 golpes e 3 tiles arados se você virar entre eles, nenhum golpe “engolido”,
   energia descontada 3 vezes.
6. **Trocar de ferramenta no meio do golpe**: comece a golpear com a enxada e aperte 8 (machado)
   logo em seguida. Esperado: o golpe em curso termina com a enxada; o próximo é com o machado.
7. **Trocar de mapa no meio do golpe**: golpeie e atravesse uma porta logo depois. Esperado:
   nenhuma lasca/partícula aparece no mapa novo.
8. **Pesca** (vídeo `06`): lance, espere o “!”, fisgue e recolha segurando Espaço (e depois com o
   botão do mouse). Esperado: só animações de pesca (nada de carinho, colheita ou rega no meio),
   um peixe por captura, energia descontada só no lançamento.
9. **Colheita, ordenha e carinho** (vídeos `07`–`09`): um item por colheita; um leite por vaca
   por dia (o segundo aperto não faz a animação); o carinho reage toda vez, também com o balde
   ou a tesoura na mão (aparece o carinho, não a ordenha nem a tosquia).
10. **Inverno** (vídeo `15` e `evidence/stabilization/vegetation/10_farm_winter.jpg`): nenhum
    mato, capim ou flor verde na neve; pinheiros e arbustos verdes com neve; árvores de folha
    larga sem folhas; borda dos canteiros com neve.
11. **Outono, verão, primavera** (vídeos `12`–`14`): copas e obstáculos coerentes com a estação;
    nada exageradamente brilhante (sem bloom).
12. **Árvores de perto**: as copas estão menos facetadas? Diga se ainda parecem “de protótipo”.
13. **Navegador** (`http://localhost:8090/`): abra com o Chrome em primeiro plano e veja se a
    tela de carregamento termina (numa das medições desta rodada ela não terminou com a janela em
    segundo plano). Jogue alguns minutos com teclado e mouse e troque de mapa e de estação. O
    resultado da medição automática está em TEST_REPORT §1c.

## Estado

Ver STATUS.md (resumo e portões), TEST_REPORT.md (evidências por portão), PERFORMANCE.md,
BUG_REGISTRY.md e NEXT_TASKS.md.
