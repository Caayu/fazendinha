# Decisões técnicas

Cada decisão registra o problema, a escolha e a alternativa descartada.

### D-01 · A simulação continua única (`fazendinha_wasm::world::Game`)
O HD-2D chama a mesma API pública que o `web/app.js` usa (lojas, presentes, culinária, mina,
decoração, sono, saves). Os comandos de jogador e o formato `FAZ1` foram extraídos para o crate
raiz no commit `2f2f2cc`. **Descartado:** reimplementar regras no crate HD-2D (duplicação proibida
pela especificação e fonte de divergência).

### D-02 · Cena decidida pelo `Game`, não pelo renderizador
`SceneKey::of(&game)` (mapa, estação, andar/semente da mina, variante da casa) escolhe a cena. As
transições de porta/borda ficam na simulação. **Corrige:** a regressão que forçava `MapId::Farm`
a cada quadro e impedia entrar em casas e na vila.

### D-03 · Tiles andáveis em `Y = 0`
O relevo só existe sob a água e fora do retângulo jogável. Assim um único raio contra o plano
`Y = 0` dá o tile exato sob o cursor, igual ao `Game::click_target`. **Descartado:** picking por
malha/física (mais caro e sujeito a divergir da colisão da simulação).

### D-04 · Retícula = tile afetado; sem “tile da frente” para clique inválido
O clique do mouse só age se `click_target` aceitar o tile sob o cursor (ou se houver personagem
sob o cursor, como no 2D). Fora do alcance a retícula fica vermelha e nada acontece. Teclado
(Espaço/E) continua usando o tile à frente — e a retícula passa a mostrar esse tile.

### D-05 · UI própria em `bevy_ui` com camadas e assinatura
* `Interaction` está obsoleto no Bevy 0.20 → `UiButton` + `RelativeCursorPosition` (respeita
  recorte e visibilidade). Camada mais alta sob o cursor vence; clique consumido não vai ao mundo.
* Overlay reconstruído só quando o hash do estado muda; rolagem preservada na mesma tela.
* Fira Sans (OFL) não tem emoji/corações/estrelas: o texto da simulação passa por `clean()` e os
  símbolos viram ícones gerados por código (coração, moeda, estrela, raio, gota, estações,
  clima, cadeado, alfinete, relógio, check). Mesma aparência no desktop e no navegador.
* Ícones de itens e retratos reutilizam o rasterizador de pixel art do núcleo.

### D-06 · Saves HD-2D em namespace próprio, importação do 2D explícita
O HD-2D nunca lê nem escreve sozinho nas chaves do jogo 2D. O título oferece “Importar saves do
jogo 2D (N)”, que **copia** para o namespace `fazendinha_hd2d_v1:`. Desktop grava em
`%APPDATA%\FazendinhaValeVerde\hd2d` com rename atômico + `.bak`. Testes, showcase, captura e
benchmark usam `SaveStore::memory()`. **Motivo:** integridade dos saves reais do jogador.

### D-07 · Início sempre no menu principal
O executável abre o título com `Game::new()` por trás (nada é carregado ou salvo até o jogador
escolher). A fazenda de demonstração só existe com `--showcase`, `--capture` ou `--benchmark`.

### D-08 · Atalhos de desenvolvedor só com `--dev`
F5–F8 (horários), P (congelar relógio), N (dormir), F9/F10 (estação/clima) mostram “[dev]” e só
existem com `--dev`/`?dev=1`. F2 (esconder HUD) e F3 (overlay de desempenho) são de usuário.

### D-09 · Telemetria honesta
`FrameTelemetry` guarda todas as amostras de uma janela de 600 quadros (nenhuma exclusão) e
conta travadas > 50 ms. O benchmark registra **todos** os quadros após o tempo de estabilização,
com P50/P95/P99/máx, quadros > 16,7/33/50 ms, contagem de entidades, tempos de construção de cena
e um teste de estresse de transições de mapa. O rastreador rAF do `index.html` também deixou de
descartar quadros longos. **Corrige:** o relatório anterior que excluía quadros > 200 ms.

### D-10 · Áudio sintetizado
Sem assets de áudio licenciados no repositório: SFX e ambiência usam tons `Pitch` do Bevy (seno),
com melodias por área (dia, noite, interior, mina), mudo e volume no menu de pausa.

### D-11 · Dependências
Nenhuma dependência nova de crates.io. Adicionados apenas `js-sys` (já no `Cargo.lock` como
dependência transitiva) e features do `web-sys` já presente (`Storage`, `Blob`, `Url`,
`HtmlAnchorElement`, `BlobPropertyBag`) para localStorage e download de saves no navegador.

### D-12 · Jornada no executável real pela entrada do Bevy
`--journey <dir>` roda o jogo normal (menu, `SaveStore` em arquivos dentro de `<dir>/saves`) e o
dirige como um jogador: toques (`TouchInput`) no centro dos botões e nos tiles, animais e moradores
projetados na tela, e teclas (`KeyboardInput`) para andar, E, Esc, Espaço e digitar o nome. O
cursor do sistema nunca é movido. Um botão só é tocado se estiver visível, habilitado e dentro da
área de recorte do painel; o resultado é conferido no estado do jogo e em disco. Teleportes
(atalhos para encurtar travessias já cobertas) aparecem na nota do passo. **Descartado:** chamar a
API do `Game` direto (provaria só a simulação, não a interface — proibido pela especificação como
prova de disponibilidade).

### D-13 · Gravação de saída no navegador preparada a cada segundo
Com a aba oculta o loop do Bevy para, então nenhum sistema consegue gravar no `pagehide`. O jogo
prepara (em memória) as gravações que `save_active` faria, a cada 1 s; a página chama
`hd2d_flush_exit_save()` em `pagehide` e `visibilitychange`. Qualquer mudança nos saves (apagar,
trocar, gravar) descarta a cópia preparada, para nunca ressuscitar uma fazenda apagada.

### D-14 · Ferramentas de cuidado agem no animal tocado
No núcleo, clicar/tocar um animal com ordenhadeira, tesoura ou feno chamava `use_active_item`, que
age no animal **mais próximo do jogador** — com a vaca ao lado, tocar a ovelha alimentava a vaca.
`Game::care_for_animal(i)` aplica a ferramenta ao animal tocado (mesmo alcance de 26 px; fora dele
o comportamento antigo continua). A correção vale também para o 2D (mesmo núcleo) e tem teste
(`care_tools_act_on_the_clicked_animal_not_the_nearest_one`).

### D-15 · Dedo vence o cursor do mouse
`update_hover` lia `window.cursor_position()` antes do toque. Em notebooks com tela de toque, o
cursor parado sobre a janela desviava o toque para onde estava o mouse. Agora um dedo na tela é o
ponteiro; sem toque, vale o mouse.

### D-16 · Vulkan continua o backend padrão no Windows, apesar do OPEN-04
No Vulkan com FPS sem limite a memória do processo sobe ~1,4 MB/min; no DX12 ela estabiliza. Não
trocamos o padrão para DX12: no DX12 o processo usa 225–240 MB a mais de bytes privados (1094 contra
852–869 MB), tem um pico de 1,4 GB no início, e o desempenho e a correção visual no DX12 não
foram medidos com o benchmark completo. Com vsync (o padrão do jogo) o Vulkan ficou estável nos
últimos 3 de 10 minutos. Quem quiser testar o contorno: `$env:WGPU_BACKEND = "dx12"` antes de
abrir o jogo. Decisão a rever com o NEXT_TASKS #9.

### D-17 · Sondas de vazamento no soak
O soak (`--soak-seconds`) registra a cada 30 s entidades, malhas, imagens e materiais
(`soak_probe`). A memória do processo sozinha não separa vazamento do jogo de comportamento do
alocador/driver; as contagens separam. Só roda com `--benchmark --soak-seconds`.

### D-18 · Toque dispara ao levantar o dedo; arrastar rola (OPEN-03)
Antes o toque disparava o botão no instante em que o dedo encostava, como o clique do mouse. Isso
impedia rolar uma lista arrastando: o dedo que começa em cima de “x1 (20g)” compraria o item.
Agora (`ui/mod.rs`, `TouchGesture`) o toque só dispara quando o dedo levanta sem ter andado mais
que 10 px; se andou, a coluna rolável (`UiScroll`) sob o ponto inicial acompanha o dedo
(`drag_scroll_offset`, em unidades da UI) e nada é acionado. O mouse continua clicando ao
pressionar, sem mudança. Cliques de mouse “fantasmas” que alguns sistemas geram a partir do toque
(enquanto o dedo está na tela ou até 0,5 s depois) são ignorados, para não acionar duas vezes.
Efeito colateral aceito: um toque rápido em sequência (levantar e tocar outro botão no mesmo
quadro) agora vê a tela já atualizada pelo primeiro toque — é o que o jogador vê.

### D-19 · Seletor de arquivo no navegador para importar `.faz` (OPEN-02)
“Importar save” no navegador abre o seletor do sistema (`<input type=file>` criado pelo jogo,
`persistence.rs::browser_pick_save_file`) em vez do `prompt()` com o texto colado. O arquivo é
lido por `FileReader` fora do loop do jogo e entregue por uma fila global
(`queue_picked_save`/`take_picked_saves`, um `Mutex`, porque o Bevy roda sistemas em outras
threads no desktop e nos testes); `import_picked_saves` importa no quadro seguinte com o mesmo
código do desktop (`import_name_from_file` dá o nome a partir do arquivo). Features novas do
`web-sys` (`HtmlElement`, `HtmlInputElement`, `Node`, `File`, `FileList`, `FileReader`): são
do mesmo crate já usado, sem nova dependência e sem mudar o `Cargo.lock`.

### D-20 · Pré-aquecimento das pipelines atrás da tela de carregamento (OPEN-05)
O renderizador só compila uma pipeline quando algo é desenhado com ela. No navegador a compilação
acontece no próprio quadro (2,1 s no primeiro quadro, e de novo na primeira noite, interior ou
bioma); no desktop ela roda em segundo plano, mas o início ainda engasgava. Agora (`warmup.rs`) o
jogo mostra um painel “Preparando os gráficos” e, por trás, mostra 28 visuais (Fazenda de dia,
noite, chuva, vento, pesca, zoom; Vila; Montanha; os 7 interiores; os 4 biomas da mina; as
estações) numa fazenda de demonstração descartável, até o `PipelineCache` do mundo de
renderização informar que não há nada compilando (lido no `Render`, depois do `Cleanup`, e
passado ao mundo principal por atômicos). Depois o estado real volta exatamente como estava. Os
saves não podem ser tocados nesse tempo: a tela fica no menu principal, onde o autosave, a
gravação de saída do navegador e a gravação ao fechar estão desligados; a jornada e a automação
do benchmark esperam o fim. A página do navegador mantém a tela de carregamento até
`hd2d_ready()` (com limite de 60 s) e mostra o progresso. `--no-warmup` (desktop) e
`?warmup=0` (navegador) desligam, para medir a diferença; o relatório sai em
`hd2d_warmup_json()` e no JSON do benchmark (`warmup`, `after_warmup_*`).

### D-21 · Personagens em camadas desenhados por código no crate HD-2D (upgrade visual)
Os sprites do fazendeiro, moradores, animais, culturas e obstáculos passaram a vir de
`crates/cozy_hd2d/src/pixelart/` em vez do rasterizador 16×24 do núcleo (`hd2d_sprites.rs`, que
continua servindo ícones e retratos da UI e o jogo 2D). Motivo: para os braços e a ferramenta se
moverem de verdade é preciso um esqueleto com partes separadas desenhadas por profundidade, o que
não cabe num sprite de 16 px. Ficou no crate HD-2D para não mexer no núcleo nem no jogo 2D. A
célula é 64×78 (64 de pé + 14 deitados no chão, D-23) com 0,032 unidade de mundo por pixel.

### D-22 · A animação lê eventos que a simulação já produz
O clipe é escolhido a partir da fila de SFX, do `swing_timer`, do estado da pesca e de diferenças
de inventário — nenhum campo novo no `Game`, nenhum save afetado. As mudanças visuais no mundo
(solo arado, rega, obstáculo removido) esperam o quadro de impacto do clipe (`ImpactGate`), no
máximo ~0,22 s; a simulação em si não espera.

### D-23 · Aba do sprite dobrada no chão
Os 14 pixels de baixo da célula do personagem são uma faixa deitada no chão à frente dele
(`build_folded_sprite_quad`). Com a câmera a 40°, um golpe de frente desenhado num quad em pé
parecia acertar o ar; deitado, ele cai no tile à frente. Para os lados e para trás a faixa fica
quase vazia.

### D-24 · Uma árvore para todos os mapas
`kit::grow_tree` substitui as duas implementações (fazenda e kit). Copa com ~15 tufos
sombreados pelo lado do sol em vez de 5 esferas grandes. Custo dentro do ruído da medição
numa RX 7700 XT (VISUAL_UPGRADE.md §4); em GPU modesta ainda não foi medido.

### D-25 · Color grading pequeno, sem bloom
`ColorGrading` da câmera varia com hora, estação e clima, com temperatura entre −0,03 e +0,06 e
saturação pós-tonemapping entre 0,82 (noite chuvosa de inverno) e 1,12 (hora dourada no verão). Valores maiores (testados: +0,07 no outono, −0,10 à noite) deixavam a
imagem laranja ou verde-azulada e as janelas sem o tom âmbar. O bloom foi testado e removido: a
direção de arte proíbe, o ganho visual era mínimo e exigia HDR.

### D-26 · Jornada ignora o mouse do sistema
Com o cursor real do Windows parado sobre a janela, o Bevy UI usa a posição dele em vez da do
toque simulado, e a jornada falhava em quase tudo (2/58 tanto antes quanto depois do upgrade).
No modo `--journey` a janela é criada com `hit_test: false` (o mouse atravessa a janela); o jogo
normal não muda.

