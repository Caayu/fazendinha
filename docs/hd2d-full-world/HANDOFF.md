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

## Estado

Ver STATUS.md (resumo e portões), TEST_REPORT.md (evidências por portão), PERFORMANCE.md,
BUG_REGISTRY.md e NEXT_TASKS.md.
