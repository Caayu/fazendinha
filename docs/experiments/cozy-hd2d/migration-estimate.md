# Estimativa de Esforço para Migração Completa — Fazendinha Vale Verde HD-2D

## 1. Diagnóstico de Viabilidade

O experimento comprovou três fatos decisivos:

1. **A identidade artística funciona de forma memorável:** a combinação de arquitetura rural 3D detalhada, iluminação solar natural com preenchimento ambiente azulado e sprites pixel art nítidos eleva imediatamente o apelo comercial do jogo sem descaracterizar o carisma original.
2. **O núcleo de simulação (`Game`) é totalmente reaproveitável:** como as regras de cultivo, calendário, ferramentas, inventário, animais, pesca, culinária, mineração e *saves* já vivem em Rust puro (`src/world.rs`, `src/types.rs`, `src/npcs.rs`, `src/mine.rs`, `src/cooking.rs`, `src/progression.rs`), **zero linhas de regras de negócio precisam ser reescritas**.
3. **A pilha Bevy 0.20 + WESL/WGSL atende Desktop e WebGPU:** um único código-fonte entrega executável nativo leve no Windows e pacote estático WebAssembly/WebGPU para navegadores modernos.

---

## 2. Escopo Restante para Migração Integral

O experimento cobriu integralmente a **Fazenda externa (`MapId::Farm`)** e o ciclo central de plantio. Para aposentar em definitivo o *renderer* 2D por software e o frontend DOM legado (`web/app.js`), restam cinco frentes claras:

| Frente de Trabalho | Escopo Técnico | Complexidade | Estimativa (1 dev sênior) |
| :--- | :--- | :---: | :---: |
| **1. Vila Mineral (`MapId::Town`) e Montanha (`MapId::Mountain`)** | Modelagem procedural/modular das fachadas das lojas (Armazém, Rancho, Ferraria, Taverna), Praça das Rosas com fonte 3D animada, Rio Cristal com ponte de madeira, cachoeira e fachada rochosa da mina; sincronização das rotas dos 9 NPCs em sprites HD-2D. | Média | **5 a 7 dias** |
| **2. Interiores (`7` mapas internos) e Mina (`MapId::Mine`)** | Dioramas 3D compactos com iluminação interna quente (*cutaway walls*) para Casa, Celeiro, Galinheiro e 4 comércios; gerador 3D de andares da mina com iluminação de cristais/tochas e rochas de minério destrutíveis; suporte às decorações posicionáveis (`PlacedDecoration`). | Média | **4 a 6 dias** |
| **3. Interfaces Modais e Sistemas de Jogo Completo** | Portar para Bevy UI os modais hoje renderizados em `web/app.js`: diálogos com retratos `48×48` dos NPCs e entrega de presentes, lojas de compra/venda e melhorias de ferramentas, minigame de pesca, cozinha/receitas, resumo matinal e painel de habilidades/progresso. | Média | **5 a 7 dias** |
| **4. Persistência (`3` slots de save) e Áudio Definitivo** | Conectar `export_save` / `import_save_buf` da `Game` a arquivos locais no Desktop (`AppData`) e `localStorage`/`IndexedDB` no navegador (com migração transparente dos saves 2D existentes); substituir os timbres procedurais `Pitch` por trilhas OGG/WAV autorais ou licenciadas comercialmente. | Baixa | **2 a 3 dias** |
| **5. Polimento Visual, QA Multiplataforma e Pipeline WebGPU** | Transições suaves de câmera entre mapas (*fade* curto), partículas sazonais completas (chuva, pétalas de primavera, folhas de outono, neve), testes automatizados E2E e workflow opcional de deploy estático WebGPU com *fallback* amigável. | Baixa–Média | **3 a 4 dias** |

**Esforço total estimado:** **19 a 27 dias úteis (~4 a 5,5 semanas)** trabalhando de forma incremental sem congelar o projeto.

---

## 3. Riscos Técnicos e Mitigações

1. **Disponibilidade de WebGPU em navegadores mais antigos ou mobile modesto**
   - *Risco:* embora Chrome, Edge, Safari recente e Firefox recente suportem WebGPU no desktop, alguns dispositivos móveis ou navegadores corporativos sem aceleração de hardware não expõem adaptador WebGPU.
   - *Mitigação:* manter a detecção explícita de `navigator.gpu.requestAdapter()` com tela clara de orientação e preservar opcionalmente a versão clássica 2D Canvas como modo de compatibilidade universal na web, enquanto a versão principal comercial foca em Desktop (Steam/itch.io) + WebGPU moderno.
2. **Tempo inicial de compilação assíncrona de shaders**
   - *Risco:* nos primeiros ~1–1,5s de abertura, o `wgpu` compila os pipelines PBR/WESL em segundo plano.
   - *Mitigação:* exibir uma cortina de carregamento suave (já implementada no host WebGPU) até que os pipelines estejam prontos antes de revelar a fazenda.
3. **Crescimento da geometria procedural em código**
   - *Risco:* construir dezenas de prédios únicos apenas via código em `meshes.rs` pode reduzir a velocidade de iteração artística nas próximas áreas.
   - *Mitigação:* manter terreno, água, árvores e cercas procedurais, mas habilitar `bevy_gltf` para importar peças arquitetônicas modulares `.glb` modeladas no Blender seguindo a mesma paleta de materiais compartilhados.
