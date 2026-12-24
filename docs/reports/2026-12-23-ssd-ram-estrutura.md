# Loft: gravação no SSD, RAM e a estrutura por trás

Relatório de 2026-12-23, escrito pelo Loft Lead a pedido do Pedro, para o Gustavo e o Leo analisarem junto.
Os outros projetos da máquina são privados e aparecem aqui como projeto A, B, C e D.

**Máquina medida:** Mac do Pedro, Apple M5, 16 GB de RAM, SSD interno de 500 GB (soldado). Cinco times de agentes
(o do Loft e os dos projetos A a D), 30 agentes; só os do Loft e do projeto A trabalharam no período.

**Como ler:** cada número diz de onde veio. "Medido" = contador do sistema ou leitura direta. "Estimativa" = conta
feita em cima de números medidos. "Não verificado" = ninguém conferiu. Código citado como `arquivo:linha` no
`develop` em `02a6a25b` (já com o PR #848).

---

## 1. Resumo

1. **O tamanho do problema (medido).** Em 49 h desde o boot o disco recebeu **2,10 TB** de gravação, cerca de
   1 TB por dia. 75% disso (1.586 GB) veio do Loft, dos agentes e do Loft CI; 12% (247 GB) do Postgres dos testes
   do projeto A; 9% (180 GB) do kernel (swap e descargas tardias). O SSD marca 0% de desgaste, mas já tem 22,4 TB
   gravados em 360 horas ligado.
2. **A suspeita do Pedro se confirma em boa parte: é estrutura, não uma feature.** São três estruturas somadas:
   - **Cada agente tem o seu ambiente e nada compilado é compartilhado.** O mesmo commit é compilado pelo Dev,
     por cada reviewer na pasta dele e pelo Loft CI no checkout dele. Na Delivery da spec #847 foram cerca de
     **255 compilações do backend para 23 submits** (11 por submit).
   - **Só o Loft CI tem fila.** Um submit acorda todos os reviewers no mesmo instante, o Dev segue para o próximo
     ticket e o CI run começa. Nada no Loft olha a memória antes de começar trabalho pesado. Um `rustc` do
     backend ocupa de 2,8 a 3,4 GB; quatro ao mesmo tempo não cabem em 16 GB.
   - **O Loft não conhece os serviços de teste do projeto.** Dado descartável é gravado com durabilidade de
     produção: era um arquivo SQLite por teste no Loft (corrigido), e é um Postgres com `fsync` por commit no projeto A
     (3,9 GB por execução da suíte, não corrigido).
3. **A estrutura multiplica, mas o custo de cada unidade é do projeto.** No Loft, cada compilação grava de 0,4 a
   2,0 GB porque o backend é um crate único e o `rustc` reescreve o cache incremental inteiro a cada build. A
   maior fatia individual da gravação é do próprio Dev (25 a 32%, estimativa), não da repetição.
4. **O que o PR #848 já cortou (medido por unidade):** suíte do backend de 5,9 para 0,82 GB; CI run do Loft de
   2,30 para 1,62 GB; rebuild de teste de 1,28 para 1,08 GB; o Dev não perde mais o cache a cada ticket.
   **Ainda não existe medição de um dia inteiro depois do merge.** O Loft novo subiu hoje às 09:56.
5. **O que continua sem solução:** a compilação repetida por agente (o maior resto), o custo de cada compilação,
   a falta de controle de admissão por memória, o Postgres do projeto A e uma série de ciclos de "apagar e refazer".
   O PR #830 trata da fila do Loft CI e tem três tickets (#857 a #859) que reduzem parte dos builds de reviewer,
   ainda sem código.
6. **O que pedimos ao Gustavo e ao Leo** está na seção 9: opinião sobre quatro mudanças estruturais (compilar
   uma vez por commit, baratear a compilação, um portão único para trabalho pesado, serviços de teste como
   conceito do Loft).

---

## 2. O que aconteceu: os problemas que o Pedro teve

| Quando | O que | Resultado |
|---|---|---|
| 2026-12-03 | O backend crescia para dezenas de GB de RAM ao reindexar memórias (fastembed registrava CoreML) | Corrigido no #602: embeddings só em CPU |
| 2026-12-11 | Simuladores iOS dos agentes ficavam ligados depois da Delivery: 9,4 GB de RAM | #714: desligados ao fim da Delivery |
| 2026-12-12 | Pegada do Loft em disco: 38 GB (simuladores 16, workspaces 17,6, transcripts 4,1); o Clean travava tudo | Spec #715: Disposable, Clean completo, limpeza por evento |
| 2026-12-17 | CI runs do projeto B de 1 linha levando mais de 1 h; serviços (Postgres) vazando de CI run cancelado | #816, #817 (spec #807) |
| 2026-12-22 | **1,5 TB gravado em 32 h**. Primeira investigação: testes criavam um arquivo SQLite por teste; cada build reescreve o cache incremental | Spec #847, PR #848 |
| 2026-12-22 16:15 | **"Seu sistema ficou sem memória de aplicativos"**: 264 serviços do macOS mortos em 3 s por falta de swap | Nada no Loft trata disso até hoje |
| 2026-12-22/23 | A Delivery que corrigia o problema gravou **mais 490 GB em 16 h**, porque rodou no Loft antigo | Ver seção 3 |

O padrão que se repete nessa lista: cada caso foi tratado como um defeito isolado, e todos têm a mesma forma.
Várias cópias de um ambiente pesado (processo, pasta, banco) existindo ao mesmo tempo, sem ninguém que enxergue o
total da máquina.

---

## 3. Os números

### 3.1 Quem gravou no disco (medido)

Contador do disco inteiro (`ioreg`, `IOBlockStorageDriver`, "Bytes (Write)") e contador por coalizão de processos
do kernel (`coalition_info_resource_usage`), que inclui processos já encerrados. O Loft é iniciado do terminal,
então Loft, agentes e Loft CI ficam na mesma coalizão.

| Quem | Do boot (12-21 09:32) até 12-22 ~17:50 (32 h) | Até 12-23 10:04 (48,5 h) | Diferença (16 h) |
|---|---:|---:|---:|
| Loft + agentes + Loft CI | 1.081,6 GB | 1.571,5 GB | **+489,9 GB** |
| Postgres (testes do projeto A) | 247,3 GB | 247,3 GB | 0 (o projeto A não trabalhou) |
| Kernel e launchd (swap, descargas tardias) | 131,6 GB | 176,7 GB | +45,1 GB |
| Chrome | 36,3 GB | 56,3 GB | +20,0 GB |
| **Disco inteiro** | **1.537 GB** | **2.083 GB** | **+545 GB** |

- A taxa do Loft ficou igual nos dois períodos: 34 GB/h nas primeiras 32 h, 30 GB/h nas 16 h seguintes.
- As 16 h da direita são a Delivery da spec #847. Ela rodou no Loft antigo: as correções só valem desde o
  restart de hoje às 09:56.
- SSD, lido do próprio drive (registro de saúde NVMe): **0% usado, 22,38 TB gravados na vida, 360 horas ligado.**
  Na tarde de 22 de dezembro eram 21,81 TB.
- Swap é a menor parte da linha do kernel: no máximo cerca de 35 GB dos 177 GB (estimativa, pelas páginas
  enviadas a swap). O resto dessa linha não foi explicado.

**O que isso significa para a vida do SSD (estimativa).** A Apple não publica a resistência dos SSDs internos.
Com as três hipóteses usuais para um drive de 500 GB:

| Gravação por dia | 300 TB (garantia típica de varejo) | 1.500 TB (3.000 ciclos) | 3.000 TB (6.000 ciclos) |
|---|---|---|---|
| 100 GB | 8 anos | 41 anos | 82 anos |
| 400 GB | 2,1 anos | 10 anos | 20 anos |
| 1,15 TB (o medido em 12-22) | **260 dias** | **3,6 anos** | 7 anos |

O drive é soldado: o fim dele é o fim da máquina.

### 3.2 Quanto custa cada unidade (medido)

| Unidade | Antes do #848 | Depois do #848 |
|---|---:|---:|
| Uma execução da suíte inteira do backend (2.235 testes) | 5,2 a 5,9 GB | 0,82 GB |
| Rebuild depois de mudar uma linha, `cargo test --no-run` (harness + binário) | 2,03 GB | 1,66 GB |
| Idem, só o harness (`cargo test --no-run --bin loft`) | 1,28 GB | 1,08 GB |
| `cargo build` (só o binário) | 0,73 GB | não medido de novo |
| `cargo check --tests` | 0,40 GB | 0,40 GB |
| Rebuild sem cache incremental (reviewers, Loft CI) | 1,09 GB | não medido de novo |
| Compilar as 281 dependências do zero | 3,3 GB | igual |
| Um CI run do Loft, checkout quente | 2,30 GB (já com os dois cortes acima) | 1,62 GB |
| Um CI run repetido do zero por causa de um teste instável | | 2,6 GB |
| Uma execução da suíte do projeto A (9.119 testes, Postgres padrão) | 3,94 GB | igual (fora do escopo) |

Por que um rebuild grava tanto: o backend é **um crate só, do tipo `bin`, com 136 mil linhas, 45% delas de teste**.
O `rustc` não atualiza o cache incremental no lugar. A cada build ele reescreve inteiros o `dep-graph.bin` e o
`query-cache.bin`, e o tamanho deles segue o tamanho do crate, não o da mudança. São 1,31 GB dos 2,02 GB de um
rebuild. Isso é do desenho do compilador (rustc dev guide) e não tem flag estável que reduza.

### 3.3 Quem compilou o quê na Delivery da spec #847

Lido dos transcripts dos agentes e dos logs do Loft CI (10,9 h, 11 tickets contando o #846, 23 submits). "Compilou"
é uma heurística sobre a saída do cargo; 97 das 204 compilações de agentes foram inferidas, não lidas da saída.

| Quem | Compilações do backend | Observação |
|---|---:|---|
| Dev | 97 | 65 delas são builds de teste completos (1,1 a 2,0 GB cada) |
| QA | 71 | 44 no commit exato que o Dev submeteu; 23 com código alterado por ele (mutação, teste próprio) |
| Security | 25 | 22 no commit exato |
| Designer | 6 | para subir o app e ver a tela |
| Code reviewer | 5 | |
| Loft CI | 51 em 27 execuções | compilava o crate duas vezes por execução no macOS (corrigido pelo #851) |
| **Total** | **255** | **11 por submit, 23 por ticket** |

Dos reviewers, **75 compilações foram no commit exato**, o mesmo que o Dev tinha acabado de compilar e que o Loft
CI estava compilando. Só 28 foram com código alterado pelo reviewer.

Divisão estimada dos 490 GB (contagens medidas, custo por unidade da tabela 3.2):

| Parte | GB (estimativa) | % dos 490 |
|---|---:|---:|
| Dev: builds e testes dele | 121 a 157 | 25 a 32% |
| Reviewers (QA, Security, Designer, Code reviewer) | 86 a 124 | 18 a 25% |
| Loft CI | 62 a 113 | 13 a 23% |
| Medições do próprio Lead e dos sub-agentes dele (investigação do SSD) | 23 a 27 | 5% |
| **Sem explicação** | **67 a 197** | **14 a 40%** |

Candidatos para a parte sem explicação, vistos nos transcripts e não medidos: 8 VMs Linux criadas e apagadas pelo
QA e pelo Dev (com 6 builds completos dentro), 12 builds de iOS, 70 Lofts de teste, cópias de binários (5 a 7 GB),
gravações propositais ao testar o medidor de Disk writes (4 a 6 GB).

### 3.4 O que ocupa o disco (medido, 12-23 10:10)

Pegada do Loft: **40,4 GB**, quase igual aos 38 GB de 12-12, mas com outra composição.

| Tipo | 12-12 | Agora |
|---|---:|---:|
| Build output nos workspaces | 4,3 GB | **28,3 GB** |
| `.git` dos clones (18 clones) | 5,1 GB | 2,8 GB |
| `scratch/` | 5,3 GB | 0,3 GB |
| Checkouts do Loft CI | não existia | 3,7 GB |
| Simuladores dos agentes | 16 GB | 0,7 GB |
| Transcripts | 4,1 GB | 1,1 GB |

- **O backend do Loft está compilado 7 vezes no disco: 24,0 GB.** Seis `.cargo-build/` (um por agente do time loft,
  de 2,2 a 8,7 GB) mais o `backend/target` do Loft CI.
- O time loft é 79% da pegada. Projeto A: 6 clones, 6 `.venv` (0,35 GB cada), 4 `node_modules`. Projeto B: 5
  clones com 0,33 GB de `.git` cada.
- A pegada não cresce, e mesmo assim 1 TB é gravado por dia. Ou seja: o problema não é acúmulo, são os mesmos
  arquivos reescritos sem parar. 18 dos cerca de 22 GB dos `.cargo-build/` têm data das últimas 24 h.
- Fora da conta, porque não deu para provar quem criou: dois simuladores genéricos com o app do Loft (12,6 GB),
  `~/.cache/uv` com 22 GB (165 ambientes de `uvx`), a VM do colima (10,5 GB).

---

## 4. O diagnóstico: seis estruturas

### E1. Um ambiente por agente; nada compilado é compartilhado

- O Loft escreve em cada workspace um `.cargo/config.toml` com `build-dir = <workspace>/.cargo-build`
  (`backend/src/agents.rs:2054-2071`). Reviewers recebem também `incremental = false`.
- O Loft CI tem um checkout por projeto, com o `target` dele (`backend/src/loft_ci.rs:292-303`).
- Foi decisão registrada: o ADR 0005 põe os workspaces fora do repo, e o ADR 0013 recusou um histórico git
  compartilhado entre agentes e um "ambiente de teste" gerenciado pelo Loft.
- Nenhum brief manda o reviewer reaproveitar o build de outro. QA e Code reviewer são orientados a ler o
  *resultado* do CI run; o brief do Security nem cita o Loft CI (`backend/src/delivery.rs:3153-3163`).
- Três frases de brief fazem o reviewer compilar: "it fails without the change" (QA), "try the behaviour" (QA) e
  "run the app on the branch" (Designer). O QA leu o CI run 60 vezes na Delivery e ainda compilou 71: ler o
  resultado não substitui ter um binário para testar.

### E2. O custo de uma compilação não depende do tamanho da mudança

- Ver 3.2. Mudar uma linha de doc dentro do crate custa o mesmo que mudar um módulo.
- O `sccache` não ajuda aqui: por desenho ele não guarda crates `bin` nem builds incrementais. É a explicação do
  "saved nothing" que levou o Loft a desligá-lo por padrão.

### E3. Só o Loft CI tem fila; nada olha a memória

- Um submit acorda todos os reviewers de uma vez (`backend/src/delivery.rs:4333-4336`), libera o Dev para o
  próximo ticket (`:4318-4322`) e dispara o CI run.
- Medido na Delivery: depois de 13 dos 23 submits, 3 ou 4 atores começaram a compilar em até 3 minutos. Máximo de
  4 compilando juntos; 2 ou mais por 48 minutos.
- O Loft só **mostra** a memória (`RAM NN%` no cabeçalho, `backend/src/system.rs:57-63`). Nenhum caminho do código
  adia, enfileira ou recusa trabalho por memória. Não existe limite de agentes rodando ao mesmo tempo.
- Os CI slots da spec #829 deixam os builds dos agentes de fora, de propósito ("Builds e testes que os agentes
  rodam nas suas próprias pastas ocuparem CI slot" está em Out of Scope).
- A leitura de memória do Loft soma páginas ativas, wired e comprimidas (`system.rs:269`). No instantâneo de
  12-22 14:11, com 134 MB livres e um `rustc` de 3,4 GB crescendo, essa conta dava 61%, "nominal". A sugestão de
  CI slots do #838 reaproveita a mesma conta para "memória livre".

### E4. Dado descartável gravado como se fosse de produção; o Loft não conhece os serviços de teste

- Loft (corrigido no #849): um arquivo SQLite por teste, WAL e `synchronous=FULL`.
- Projeto A (aberto): um Postgres compartilhado, com `fsync`, `synchronous_commit` e `full_page_writes` ligados. Uma
  execução da suíte faz cerca de 1 milhão de commits e grava 3,94 GB para deixar um banco de 0,17 GB. Detalhes
  na seção 7.
- Projeto B: a receita de CI faz dois `initdb` por CI run e reaplica 240 migrações, com durabilidade padrão.
- O Loft não cria, não reaproveita, não configura e não apaga bancos, Redis ou containers de teste. Os 247 GB do
  Postgres aparecem no medidor novo como "not attributed" (`backend/src/disk_writes.rs:8-9`).

### E5. Ciclos de apagar e refazer, e manutenção multiplicada pelo número de clones

- O Sweep apaga build output parado há 3 dias; o agente reinstala ou recompila na volta. Todos os `.venv` e
  `node_modules` do projeto A nasceram depois do boot, em clones que existem desde 12-01.
- Reviewers perdem o Build cache ao fim de cada ticket.
- Um check vermelho faz o Loft CI repetir do zero com `git clean -ffdx`, que apaga `target` e `node_modules`
  (`loft_ci.rs:1594-1599`): 281 crates de novo.
- **O Sweep roda `git gc` em todo clone, todo dia e 10 minutos depois de cada start do Loft.** Hoje às 10:06 o
  pack principal de 15 dos 18 clones foi reescrito inteiro, inclusive os de times parados: cerca de 2,4 GB
  gravados em repositórios onde nada mudou (conferido pelas datas dos packs).
- O checkout do Loft CI busca todas as branches (`loft_ci.rs:1395`), então baixa a `pr-assets`: 0,83 GB dos
  0,93 GB do `.git` dele, de novo a cada vez que o checkout é recriado.
- Os limites do Sweep são por agente (6 GB de cache + 8 GB de dependências), nunca por projeto ou por máquina:
  seis agentes de um projeto Rust podem chegar a 84 GB antes de qualquer corte.

### E6. Cada rodada repete tudo

- Cada submit com conteúdo novo é um CI run inteiro e acorda os reviewers de novo.
- A Delivery da spec #847 (com o ticket #846 junto) teve 10 Change rounds de ticket. **Quatro delas mudaram
  muito pouco**: uma linha de `CLAUDE.md`, uma linha de teste, um teste, três arquivos do frontend. Cada uma ganhou
  um CI run completo (compilação do backend e suíte inteira) e nova revisão.
- Três CI runs foram repetidos do zero por testes instáveis (os dois que terminaram levaram 17 e 14 minutos). Um
  ficou pendurado 65 minutos.
- Das 9 Change rounds do PR #848, nenhuma foi sobre o tamanho do corte: quatro foram testes faltando, três números
  ou textos errados, uma linha de doc, uma de segurança.

### O que não é estrutura

- **VMs Linux criadas por agentes** para checar código de Linux: 7 inícios desde o boot, de 2 a 8 GiB de RAM cada.
  As três ondas de pressão de memória de 12-23 coincidem com uma VM subindo junto com um CI run. É escolha do
  agente, não uma feature do Loft, mas nada limita.
- **As medições da própria investigação** gravaram de 23 a 27 GB.
- Processos esquecidos não são causa hoje: às 10:08 havia um único órfão (`sleep 600`).
- Os agentes em si são baratos: 75 a 115 MB por processo `claude`, o Loft cerca de 0,3 GB.

Achado lateral, não investigado a fundo: testes do backend e Lofts de teste deixam pastas de sessão do Claude Code
em `~/.claude/projects` (1.154 hoje, 102 nas últimas 17 h). Na mais nova, o `claude` de verdade foi iniciado com um
prompt de Delivery. Nas 400 mais novas não há resposta do modelo gravada (conferido), então não parece gastar
tokens, mas ninguém mediu o que isso custa.

---

## 5. O que já mudamos

### 5.1 PR #848 (spec #847), no `develop` desde 12-23 09:38

| Ticket | Problema | O que mudou | Medido (Dev, repetido pelo QA) |
|---|---|---|---|
| #849 | A suíte gravava um arquivo SQLite por teste | Estado de teste em `:memory:`; 27 testes pedem arquivo de propósito | 5,9 → 0,82 GB por execução |
| #850 | Rebuild com strip automático e comandos caros | `strip = "none"`; `CLAUDE.md` orienta `cargo check --tests` e `cargo test --bin loft <filtro>` | 1,28 → 1,08 GB (harness); 2,03 → 1,66 GB |
| #851 | No macOS o CI run compilava o backend duas vezes | O check de voz não compila no macOS | 2,30 → 1,62 GB por CI run |
| #852 | A Change round não dizia "não rode a suíte inteira" | A frase entra em todos os wakes do Dev | Texto; não medido |
| #853 | O Sweep apagava o cache incremental do Dev a cada ticket | Limite de 2 para 6 GB | Primeiro build depois do Sweep: 59 → 15 s |
| #854 | O medidor só existia no macOS e não via o disco inteiro | Disk writes pelo total do disco, em macOS, Linux e Windows | Total bate com o contador do sistema |
| #855 | O Loft CI não aparecia no medidor | Amostra a cada 2 s, por projeto | 97 a 99% atribuído; processos de 1 s, só 25% |
| #856 | Não dava para saber se o hardware estava sofrendo | SSD wear lido do drive, projeção de vida, aviso abaixo de 5 anos | Lê 0% e 22,3 TB, igual a um leitor separado |
| #862, #863 | Achados da própria Delivery | Pergunta ao usuário durante a Delivery; porta dos testes do kit | |

Decisões do Pedro que moldaram a spec:
- **Sem freio e sem limite diário.** O Loft só avisa. ("Eu queria uma forma de não ter que me preocupar com isso.")
- RAM disk para os testes ficou fora: prende de 0,5 a 2 GB numa máquina de 16 GB.
- O Dev mantém o cache incremental: sem ele são 31 s a mais por build, em mais de 100 builds por dia.
- **Dividir o backend em crates ficou anotado para o Gustavo e o Leo investigarem**, sem promessa de corte.

### 5.2 PR #830 (spec #829), rascunho em Delivery

É uma spec sobre **tempo de espera e visibilidade** do Loft CI. Só três tickets dela tratam de gravação.

| Estado | Tickets |
|---|---|
| Fechados | #831 CI slots (projetos diferentes rodam juntos), #832 CI locks, #833 lugar na fila herdado, #834 posição e início estimado, #835 repetir sozinho depois de timeout, #836 medir CPU e memória de cada CI run, #837 cartão em Settings, #838 sugestão de mais ou menos CI slots, #839 conferir o disco antes do CI run |
| Em construção | #840 aviso de comando lento |
| Abertos, sem código | #841 histórico de 30 dias, #842 a atualização espera os CI runs, #843 checks por caminho |
| Abertos, sem código, sobre gravação | **#857** `ci_run` procura testes no log; **#858** todo reviewer lê e espera o CI run em vez de compilar; **#859** CI output: o CI run guarda o app compilado para o reviewer subir |

Limites declarados na própria spec:
- #857 a #859 são **orientação, não bloqueio**. Estimativa da spec: dos cerca de 68 GB por dia que os reviewers
  gravam compilando, 37 deixam de ser gravados e 27 ficam.
- Os builds com código alterado pelo reviewer continuam na pasta dele.
- O `loft-ci.toml` do próprio Loft não ganha `paths` nem `outputs` nesta spec, porque um Loft desatualizado recusa
  a receita. Para o repo do Loft, #843 e #859 só valem depois de uma mudança futura da receita.
- Com mais de um CI slot, dois CI runs de projetos diferentes podem somar mais um `rustc` aos picos da seção E3.

---

## 6. O que já melhorou e o que ainda não sabemos

**Melhorou, medido por unidade:** os números da tabela 5.1. Pegada em disco: `scratch/` de 5,3 para 0,3 GB e
simuladores de 16 para 0,7 GB (spec #715).

**Estimativa do efeito num dia (nossa conta, não medida):**
- A spec #847 estimou de 1,15 para 0,55 TB por dia no dia de 12-21/22. Aquele dia teve 65 execuções da suíte
  inteira (38 de agentes, 27 do Loft CI), que é onde o #849 mais corta.
- Num dia como o da Delivery da #847, com poucas suítes inteiras, o corte fica entre um quarto e um terço da parte
  que sabemos precificar. Compilar passa a ser cerca de três quartos do que sobra.

**Ainda não sabemos:**
- **Quanto se grava num dia inteiro com o Loft novo.** Em 25 minutos logo depois do restart (10:04 a 10:29) a
  coalizão do Loft gravou 14,5 GB, a mesma taxa de antes. Não serve como medida, porque o intervalo tem custos de
  uma vez só: o Sweep reescreveu os packs (2,4 GB, medido); o perfil de build mudou, então o primeiro build de cada
  pasta recompila as 281 dependências (3,3 GB cada; provável, não conferido pasta a pasta); a Delivery da #829
  voltou com reviewers; e os seis agentes desta investigação rodaram na mesma coalizão. Precisa de 24 a 48 h. O
  medidor novo guarda totais de 5 minutos por 8 dias em Settings → Disk.
- Quanto os reviewers ainda compilam depois de #857 a #859 (o Lead prometeu repetir a medição de 30 h).
- De onde vêm os 14 a 40% sem explicação da seção 3.3 e a maior parte da linha do kernel.

---

## 7. Não é só o Loft: os outros projetos

| Projeto | Stack | Onde está o custo | Receita de Loft CI |
|---|---|---|---|
| loft | Rust, web, iOS | Compilar (E1, E2) | sim |
| A | Python, pytest, Postgres, Vite | O banco (E4) | sim: suíte inteira a cada submit |
| B | Django, Postgres | Dois `initdb` e 240 migrações por CI run (não medido) | sim; 3 CI runs até hoje |
| C, D | Next.js | Sem atividade desde novembro | não |

**A estrutura é a mesma em todos:** um clone, um conjunto de dependências e um banco por agente, mais os do Loft
CI, e o mesmo commit testado pelo Dev, por cada reviewer e pelo CI. Só o custo de compilar é exclusivo do Loft.

O caso do projeto A, do boot até 12-22 17:15 (31,5 h):
- 33 tickets, 60 submits, **56 CI runs da suíte inteira** (9.100 a 9.400 testes, 11 a 25 minutos cada). O passo
  do pytest do Loft CI ocupou 55% do tempo desde o boot.
- Os agentes seguiram o brief e não rodaram a suíte inteira: Dev 239 comandos de pytest filtrado, QA 102,
  Security 70. Todas as execuções inteiras são do Loft CI.
- Uma execução inteira, medida pelo Lead do projeto A em clusters privados: **3,94 GB** no disco com o Postgres padrão;
  2,21 GB só com `synchronous_commit=off`; 1,83 GB com `fsync`, `full_page_writes` e `synchronous_commit`
  desligados. Mesmo tempo de execução.
- Por quê: cerca de 1 milhão de commits, cada um com descarga própria; 0,71 GB de WAL viram 1,56 GB de gravação
  de WAL; o sistema de arquivos soma mais metade em cima. Dez testes fazem 64% do WAL (três são testes de
  migração).
- No servidor compartilhado: 413 checkpoints desde o boot, **191 forçados por `DROP DATABASE`**. Qualquer agente
  que apaga o banco dele força um checkpoint do servidor inteiro. Agentes usaram 55 nomes de banco diferentes.
- O WAL gerado foi de 62 GB; o disco recebeu 247 GB (4 vezes). A divisão do resto não foi medida.
- Histórico do servidor: entre 11-13 e 12-04, antes de o projeto A ter Loft CI, foram 1.115 GiB de WAL (149 GiB num
  único dia). Na mesma proporção seriam perto de 4,8 TB no disco em 22 dias (estimativa; não verificado que
  eram os testes do projeto A).
- A documentação do projeto A ainda manda Dev, QA e Code Review rodarem o pytest inteiro antes de cada entrega, o
  oposto do brief do Loft.

O que o Loft faz hoje que vale para todo projeto: a frase "rode só os testes que sua mudança toca", as regras do
Sweep e o medidor de Disk writes. O Loft não configura nada para Python ou Node (nenhum `UV_*` ou `PNPM_*` no
código) e escreve o `.cargo/config.toml` até nos workspaces dos projetos A e B, onde não serve para nada.

---

## 8. RAM

Linha do tempo (log do macOS e relatório JetsamEvent):

| Quando | O que | O que rodava |
|---|---|---|
| 12-22 11:52 a 13:36 | 4 ondas de daemons ociosos encerrados pelo macOS | 5 a 8 agentes ativos, CI runs em sequência |
| 12-22 14:11 | Instantâneo: **134 MB livres**; um `rustc` com 3.449 MB (1 minuto de vida); pytest do projeto A com 1.234 MB | CI run do projeto A, QA do Loft compilando mutações |
| **12-22 16:15** | **264 serviços mortos em 3 s por "low-swap"; painel de falta de memória por 37 s** | `cargo build` do QA, `cargo test` do Security, CI run do projeto A; os três reviewers do #837 tinham subido Loft de teste, Vite e Chrome nos 10 minutos anteriores |
| 12-23 03:28, 06:04, 06:48 | Ondas de daemons encerrados | Em todas: uma VM Linux (5, 8 e 7 GiB) subindo junto com um CI run |
| 12-23 03:50 | Dentro da VM de 5 GiB o `rustc` foi morto; o QA recriou a VM com 8 GiB | |
| 12-23 10:18 | Um `cargo test` do Dev: memória sem uso cai de 3.958 para 410 MB em 10 minutos | 2 agentes e 1 CI run |

- A máquina sem builds usa cerca de 5,6 GB; sobram uns 10 GB. Três compilações do backend, ou uma compilação
  mais uma VM de 7 GiB, usam tudo.
- O painel apareceu uma vez em 48 h. A pressão mais leve é diária.
- O swap ficou em 2 GiB e não cresceu; por quê, não foi verificado.
- O macOS encerra com SIGKILL um processo que fica sem memória. O Loft sabe disso (`agents.rs:3045`), mas não avisa
  o usuário de que pode ter sido falta de memória.

**O que existe e o que falta:**

| Existe | Falta |
|---|---|
| Uma execução por agente | Limite de agentes ao mesmo tempo |
| Um CI run por vez (CI slots no #830) | Builds dos agentes contarem em algum limite |
| Medida de CPU e memória por CI run (#836), guardada | Qualquer ação em cima dessa medida |
| Navegadores de teste encerrados ao fim da execução | Servidores soltos só são encerrados depois de 4 h ocioso |
| Simuladores desligados ao fim da Delivery | Limite de tamanho ou de número de VMs |
| `RAM NN%` na tela | Adiar ou recusar trabalho com memória curta |

---

## 9. Soluções possíveis, para discutir

Nada aqui está decidido. Para cada uma: o que ataca, o que se espera e o risco. As fontes externas ficaram fora deste
arquivo (seção 12).

### 9.1 Estruturais (é aqui que queremos a opinião de vocês)

**S1. Compilar cada commit uma vez: o Loft CI constrói, os reviewers consomem.** Ataca E1.
- O CI run guarda, por commit, o app (isso é o CI output do #859) **e o binário de teste**. O reviewer roda um
  subconjunto de testes nesse binário sem compilar. O Rust tem isso pronto no `cargo nextest archive`; sem
  dependência nova, uma pasta com chave (commit, toolchain, perfil) faz o mesmo.
- Esperado (estimativa): some a maior parte das 75 compilações "no commit exato" por Delivery como a da #847, de
  50 a 85 GB dos 490, e até três `rustc` simultâneos a menos, o que também ajuda a RAM.
- Trabalho conhecido: 3 usos de `env!("CARGO_BIN_EXE_loft")` em `backend/tests/` e o `agents.rs:2048` precisam
  virar caminhos resolvidos em tempo de execução.
- Não resolve: os builds com código alterado pelo reviewer (28 na Delivery) e os builds do Dev.
- Pergunta: aceitar que a revisão dependa de um único construtor muda a independência dos reviewers? E os
  reviewers devem esperar o CI run ficar pronto antes de acordar, em troca de tempo de Delivery?

**S2. Baratear cada compilação.** Ataca E2, que é a maior fatia (o Dev).
- Dividir o crate, ou tirar os testes de dentro dele (45% do código; o cache do harness é o maior: 867 MB contra
  439 MB do binário). Só o crate editado e os dependentes reescrevem cache.
- O ganho é **desconhecido** e pode ser negativo (mais binários de teste, cada um com cerca de 200 MB de link).
  69 dos 88 módulos formam um ciclo de dependências; há 474 usos do estado de teste compartilhado e 80 ganchos de
  teste no código de produção.
- Pedido: vale um protótipo medido? Qual corte de crate vocês tentariam primeiro?
- Alternativa descartada pelo Pedro: desligar o incremental do Dev (1,09 GB em vez de 2,02 GB, mas 39 s em vez
  de 8 s por build).

**S3. Um portão único para trabalho pesado na máquina.** Ataca E3.
- Hoje cada `cargo` e cada CI run enxerga só a si mesmo. Um token por máquina, pego antes de um passo pesado,
  cobriria agentes e Loft CI juntos. O Cargo tem um gancho pronto (`build.rustc-workspace-wrapper`, só para o
  crate do projeto). O macOS tem o sinal de pressão de memória (`kern.memorystatus_vm_pressure_level`), mas não
  tem orçamento de memória por grupo de processos como cgroups no Linux ou Job Objects no Windows.
- Variante mais simples: escalonar o fan-out (os reviewers não acordam todos no mesmo segundo).
- Decisão de produto em aberto: o Pedro recusou freio por **gravação**. Segurar trabalho por **memória** ficou
  como "assunto separado" e nunca foi decidido. Um agente parado esperando token precisa mostrar por quê.

**S4. Serviços de teste como conceito do Loft.** Ataca E4, e vale para todo projeto.
- A receita de CI declara o serviço (um cluster Postgres descartável, com configuração sem durabilidade, um por
  CI run ou por agente) e o Loft cria, mede e apaga. O medidor passa a atribuir a gravação ao projeto.
- O ADR 0013 recusou "um ambiente de teste que o Loft gerencia para todo projeto". Vale reabrir com estes números?
- Sem mudar o Loft, o projeto A já pode: cluster só de testes com `fsync`, `synchronous_commit` e `full_page_writes`
  desligados (3,94 → 1,83 GB medidos), banco por modelo (template) em vez de `dropdb` + migrações, e olhar os
  10 testes que fazem 64% do WAL. Essas configurações só servem para dado que se pode recriar.

**S5. Menos rodadas inteiras.** Ataca E6.
- Checks por caminho (#843) e aplicar no `loft-ci.toml` do próprio Loft: uma mudança só de doc ou só de frontend
  (2 das 10 Change rounds acima) não deveria compilar o backend nem rodar a suíte.
- Repetição por teste instável: antes de apagar `target` e recompilar 281 crates, repetir só o check que falhou.
- Consertar os dois testes instáveis conhecidos (Follow-ups `9b324f4e` e `93fda6bd`).

### 9.2 Pequenas, sem decisão de arquitetura

| O que | Efeito esperado |
|---|---|
| `git gc` do Sweep só em clone que mudou desde o último | 2,4 GB a menos por start do Loft e por dia |
| Checkout do Loft CI sem a branch `pr-assets` | 0,83 GB a menos por checkout recriado |
| Trocar a leitura de memória pelo nível de pressão do sistema, inclusive na sugestão do #838 | O aviso passa a refletir a pressão real |
| Brief do Security citar o CI run (já está no #858) | Menos builds do Security |
| Orientar o uso de VMs Linux: uma por vez, reaproveitada entre tickets | Menos picos de RAM e menos builds completos dentro de VM nova |
| Limites do Sweep por projeto, não só por agente | Teto de disco previsível |
| Corrigir a documentação do projeto A | Tira a instrução de rodar o pytest inteiro |

### 9.3 Paliativo

**SSD externo para as pastas de build e os checkouts do Loft CI.** Não reduz nada, só move a gravação para um
drive que dá para trocar. É uma mudança de caminho (`build-dir`). Funciona hoje na máquina do Pedro; não serve como
resposta do produto.

### 9.4 Olhamos e não recomendamos

| Ideia | Por quê |
|---|---|
| Uma pasta de build compartilhada por todos os agentes | O Cargo trava a pasta inteira (um build por vez), e dois checkouts do mesmo repo sobrescrevem o resultado um do outro. O cache entre workspaces do Cargo ainda é nightly |
| `sccache` | Não guarda crate `bin` nem build incremental; só as dependências, que já são compiladas uma vez por pasta |
| Worktrees ou histórico git compartilhado | O git não é onde se grava: 88 MB por clone contra 3,3 GB de um build frio |
| RAM disk | Descartado pelo Pedro; numa máquina de 16 GB a memória presa volta como swap |
| Outro linker no macOS | O linker da Apple já é o rápido; não muda os bytes gravados |
| Freio ou limite diário de gravação | Descartado pelo Pedro |

Outras ferramentas de agentes em paralelo (Claude Code, Codex, Cursor) usam um worktree por agente e aceitam a
duplicação de dependências e builds; nenhuma documenta compartilhar o que foi compilado. O que o Loft tem a mais é
vários agentes compilando **o mesmo commit**.

---

## 10. Perguntas para o Gustavo e o Leo

1. Nas máquinas de vocês os números são parecidos? Depois de atualizar, Settings → Disk mostra o total do disco
   e o SSD wear. Tenho também um script (`smart.py`) que lê o drive
   sem instalar nada; peçam se quiserem.
2. S1: o Loft CI como único construtor é aceitável? `nextest` ou pasta com chave por commit?
3. S2: vale o protótipo de divisão do crate? Por onde cortar?
4. S3: o Loft deve segurar trabalho por memória? Um portão só para agentes e CI, ou só escalonar os reviewers?
5. S4: reabrir a decisão do ADR 0013 sobre ambiente de teste gerenciado?
6. Numa máquina hospedada com vários Lofts, o que muda? Tudo aqui é por Loft; a máquina é uma só.

---

## 11. Limites deste relatório

- Uma máquina, 49 h, dois times ativos. Os projetos B, C e D foram só lidos, não observados.
- As contagens de compilação vêm de uma heurística sobre os transcripts: na Delivery da #847, 97 de 204 foram inferidas. Comandos
  dentro de scripts ou em segundo plano escapam.
- De 14 a 40% dos 490 GB da Delivery não têm explicação. A linha do kernel (180 GB) também não.
- Os "antes" do #848 foram medidos só pelo Dev; o QA repetiu os "depois".
- Windows e Linux: o medidor rodou numa VM Linux; o código de Windows só rodou no CI do GitHub. Nada sobre
  desgaste foi medido fora do macOS.
- A resistência real do SSD da Apple não é pública; a tabela de vida é hipótese.
- Não foi lido o banco do Loft em uso nem o log do Sweep (ficam na pasta `.loft`, fora do alcance do Lead).

## 12. O que ficou fora deste arquivo

Os relatórios de cada área (PRs, builds, pegada em disco, RAM, outros projetos, catálogo de soluções com fontes) e os
scripts de medição não estão neste repositório, porque citam os projetos privados pelo nome. O Pedro tem todos e pode
passar em particular.
