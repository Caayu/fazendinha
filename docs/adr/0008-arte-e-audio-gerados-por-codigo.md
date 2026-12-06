# ADR 0008 · Pixel art e áudio gerados por código, sem assets externos

**Status:** aceito (reúne D-10 e D-21).

## Contexto

O repositório não tem imagens de sprites nem arquivos de áudio. Tudo é desenhado ou sintetizado em
tempo de execução:

* **jogo 2D**: `src/render/` desenha tiles, personagens e efeitos num framebuffer RGBA de 480×270
  pixels que o `web/app.js` copia para o `<canvas>`; `src/hd2d_sprites.rs` rasteriza ícones de
  itens e retratos; o áudio usa osciladores do Web Audio (`createOscillator` em `web/app.js`);
* **HD-2D**: `crates/cozy_hd2d/src/pixelart/` desenha personagens em camadas com esqueleto e 19
  clipes de animação, animais, culturas e ferramentas; a cena 3D é feita de malhas procedurais
  (`meshes.rs`, `scene/kit.rs`); os sons são tons sintetizados (`audio.rs`). Os únicos assets em
  disco são os shaders (`assets/shaders/*.wesl`) e a fonte Fira Sans (licença OFL,
  `assets/fonts/`).

## Problema

Assets externos exigem licença, pipeline de importação, versionamento de binários e aumentam o
download. Ao mesmo tempo, arte e som feitos por código são mais difíceis de iterar.

## Alternativas consideradas

1. **Sprites e áudio em arquivos** (PNG/OGG) com atlas: fluxo padrão da indústria, permite artistas
   sem programar; exige licenças e ferramentas.
2. **Geração offline** (um script gera PNGs que vão para o repositório): mistura as duas coisas.
3. **Geração em tempo de execução** (escolhida).

## Decisão

Manter a geração por código, com paletas e proporções definidas em constantes nos módulos de pixel
art, e documentar a direção de arte em `docs/hd2d-full-world/ART_DIRECTION.md` e
`VISUAL_UPGRADE.md`.

## Justificativa

Nenhum problema de licença, repositório sem binários de arte, visual determinístico (mesmas
entradas → mesmos pixels), e o mesmo código serve desktop e web.

## Consequências positivas

* Variações (estações, cores de telhado, aparência dos moradores) são parâmetros, não arquivos.
* Diferenças entre plataformas reduzidas: os pixels saem do mesmo código.

## Consequências negativas

* Iterar a arte exige editar Rust e recompilar; não há ferramenta visual.
* Muito código de desenho (`pixelart/` tem milhares de linhas) e números de coordenadas que só
  fazem sentido olhando a imagem resultante.
* Gerar texturas tem custo de CPU na inicialização; o pré-aquecimento (D-20, `warmup.rs`) trata
  das pipelines de GPU. O custo da geração das texturas em si **não foi medido** separadamente.

## Quando reconsiderar

* Se entrar um artista no projeto, ou se o volume de arte (Living Village, Narrative & Identity)
  tornar a geração por código o gargalo de produção: aí vale um pipeline de assets (atlas PNG)
  convivendo com a geração procedural para variações.
