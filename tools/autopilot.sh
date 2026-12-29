#!/usr/bin/env bash
# Autopilot MiniVilleAuto : enchaîne les prompts de docs/PROMPTS.md sans intervention.
# Chaque prompt = une session `claude -p` neuve (contexte vierge). L'état passe par git,
# docs/PROGRESS.md et le dossier .autopilot/ (ignoré par git).
#
# Usage :   tools/autopilot.sh 5            # démarre au prompt P05
# Arrêt :   touch .autopilot/STOP           # s'arrête proprement après le prompt en cours
#           Ctrl-C                          # arrêt immédiat (le prompt sera repris au relancement)
# Options (variables d'environnement) :
#   WEEKLY_RESET=stop|resume   limite hebdo atteinte : s'arrêter (défaut) ou attendre la remise à 0 puis continuer
#   ALLOW_GAPS=1               démarrer même si un prompt avant START n'est pas fini
#   DRY_RUN=1                  affiche le prompt qui serait lancé, sans appeler claude
#   MAX_FAILS=3                échecs (hors limite d'usage) tolérés par prompt avant de s'arrêter
#   SESSION_TIMEOUT=5h         durée max d'une session
# Conseil : `systemd-inhibit --what=sleep tools/autopilot.sh 5` pour empêcher la mise en veille.

set -uo pipefail
cd "$(dirname "$0")/.."

START="${1:?usage: tools/autopilot.sh <numéro du premier prompt, ex. 5>}"
START=$((10#$START))
# Dernier prompt écrit dans le plan.
LAST=$(grep -oE '^### P[0-9]+' docs/PROMPTS.md | grep -oE '[0-9]+' | sort -n | tail -1)
LAST=$((10#${LAST:?aucun prompt dans docs/PROMPTS.md}))
A=.autopilot
WEEKLY_RESET="${WEEKLY_RESET:-stop}"
MAX_FAILS="${MAX_FAILS:-3}"
SESSION_TIMEOUT="${SESSION_TIMEOUT:-5h}"
mkdir -p "$A/done" "$A/summaries" "$A/logs"

log() { echo "[$(date '+%F %T')] $*" | tee -a "$A/autopilot.log"; }
notify() { notify-send "MiniVilleAuto autopilot" "$*" 2>/dev/null || true; }
pad() { printf '%02d' "$1"; }

# Un prompt est fini s'il a un marqueur, ou si PROGRESS.md le dit terminé/mergé.
finished() {
  local p; p=$(pad "$1")
  [[ -e "$A/done/P$p" ]] || grep -Eq "^\| P$p \|.*\| (mergé|terminé)" docs/PROGRESS.md
}

next_prompt() {
  local i
  for ((i = START; i <= LAST; i++)); do
    finished "$i" || { echo "$i"; return 0; }
  done
  return 1
}

# Extrait le bloc ```text de la section "### Pnn" de docs/PROMPTS.md.
prompt_block() {
  awk -v h="### P$(pad "$1") " '
    index($0, h) == 1 { on = 1; next }
    on && /^```text/ { grab = 1; next }
    on && grab && /^```/ { exit }
    on && grab { print }
  ' docs/PROMPTS.md
}

# Attend jusqu'à l'epoch $1 ; renvoie 1 si STOP apparaît.
wait_until() {
  while (( $(date +%s) < $1 )); do
    [[ -e "$A/STOP" ]] && return 1
    sleep 30
  done
}

read -r -d '' PREAMBLE <<'EOF' || true
MODE AUTOPILOT. Aucun humain ne répond pendant cette session : ne pose aucune question, décide avec le bon sens et CLAUDE.md.
Suis le protocole de CLAUDE.md §11 avec ces exceptions :
- Merge autorisé par l'humain, push INTERDIT. Pas de "OK merge" à attendre : en fin de prompt, quand tout est vert, tu merges toi-même (voir la dernière consigne).
- Branche : crée `pNN-sujet` depuis `main` (à jour, arbre propre).
- `git add` uniquement les fichiers du périmètre du prompt. Jamais `git add -A` ni `git add .`. Ne touche pas à tools/autopilot.sh ni à .autopilot/ (sauf les marqueurs ci-dessous).
- Les « À tester toi-même » et l'acceptation visuelle demandent un humain : fais toutes les vérifications automatiques possibles (check, fmt, clippy, tests), puis liste le reste comme « à valider par l'humain ».
- Dans docs/PROGRESS.md, mets le statut du prompt à « mergé (date) » AVANT de merger, et mets à jour le compteur et la ligne « Avancement ». Les tests humains restent listés comme « à valider par l'humain » dans le résumé.
- Écris ton message final de 4 parties (CLAUDE.md §11.9) dans .autopilot/summaries/PNN.md, puis réponds-le aussi en fin de session.
- Fin de prompt, dans cet ordre, seulement si fmt, clippy et tests sont verts et tout est commité : `git checkout main && git merge --ff-only pNN-sujet && git branch -d pNN-sujet`, puis `touch .autopilot/done/PNN`. Jamais `git push`. Si le fast-forward échoue : BLOCKED, ne force rien.
- Bloqué (même erreur après 3 tentatives, sudo ou apt nécessaire, asset à télécharger, dépendance hors tableau, accord humain indispensable) : écris la raison en une ou deux phrases dans .autopilot/BLOCKED, commite le travail sain, arrête-toi. Ne contourne jamais une règle de CLAUDE.md pour avancer.
GESTION DU CONTEXTE (ta fenêtre est limitée) :
- Mets à jour docs/PROGRESS.md et commite après chaque étape qui compile : tout l'état doit survivre à une session coupée.
- Filtre les sorties longues : `cargo ... 2>&1 | tail -40`, `grep`, `head`. Lis les fichiers par plages (offset/limit), jamais en entier sans besoin.
- Confie les explorations larges (sources Bevy/avian dans ~/.cargo/registry) à un sous-agent Explore et garde sa conclusion, pas ses lectures.
- Ne relis pas ce que tu as déjà vu. Ne recopie pas de gros blocs de code dans tes messages.
EOF

full_prompt() {
  local n="$1" p; p=$(pad "$1")
  local body; body=$(prompt_block "$n")
  [[ -n "$body" ]] || { log "bloc de prompt P$p introuvable dans docs/PROMPTS.md"; return 1; }
  printf 'Exécute le prompt P%s ci-dessous. Lis d'"'"'abord docs/PROGRESS.md et `git log --oneline -15`.\n' "$p"
  if git branch --list "p$p-*" | grep -q .; then
    printf '\nREPRISE : une session précédente a déjà commencé P%s (branche p%s-*). Lis `git status`, `git log` et PROGRESS.md, puis termine seulement ce qui manque. Ne refais pas ce qui est fait.\n' "$p" "$p"
  fi
  printf '\n%s\n' "$body"
}

# Cherche une limite d'usage dans le log stream-json. Sortie : "<epoch> <type>" ou vide.
limit_info() {
  local f="$1" r
  r=$(jq -rc 'select(.type=="rate_limit_event") | .rate_limit_info
              | select(.status=="rejected") | "\(.resetsAt // 0) \(.rateLimitType // "inconnu")"' "$f" 2>/dev/null | tail -1)
  if [[ -z "$r" ]] && jq -e 'select(.type=="result" and .is_error==true)
        | select((.result // "") | test("hit your .*limit|usage limit"; "i"))' "$f" >/dev/null 2>&1; then
    r="0 inconnu"
  fi
  echo "$r"
}

CHILD=""
trap 'log "interruption"; [[ -n "$CHILD" ]] && kill "$CHILD" 2>/dev/null; exit 130' INT TERM

# --- Contrôle de départ : pas de trou avant START ---
if [[ "${ALLOW_GAPS:-0}" != 1 ]]; then
  for ((i = 1; i < START; i++)); do
    if ! finished "$i"; then
      log "P$(pad "$i") n'est ni terminé ni mergé (docs/PROGRESS.md). Fais-le d'abord (START=$i), ou ALLOW_GAPS=1 pour forcer."
      exit 2
    fi
  done
fi
if [[ "${DRY_RUN:-0}" != 1 && -n "$(git status --porcelain --untracked-files=no)" ]]; then
  log "arbre git sale (fichiers suivis modifiés) : commite ou range, puis relance."
  exit 2
fi
rm -f "$A/STOP" "$A/BLOCKED"
log "autopilot démarré, premier prompt : P$(pad "$START")"

declare -A fails
while :; do
  [[ -e "$A/STOP" ]] && { log "STOP demandé, arrêt."; break; }
  [[ -e "$A/BLOCKED" ]] && { log "BLOQUÉ : $(cat "$A/BLOCKED")"; notify "bloqué : $(head -c 150 "$A/BLOCKED")"; break; }
  n=$(next_prompt) || { log "tous les prompts jusqu'à P$LAST sont finis."; notify "tous les prompts sont finis"; break; }
  p=$(pad "$n")
  prompt=$(full_prompt "$n") || break

  if [[ "${DRY_RUN:-0}" == 1 ]]; then printf '%s\n' "$prompt"; break; fi

  out="$A/logs/P$p.$(date +%Y%m%d-%H%M%S).jsonl"
  log "lancement P$p (log : $out)"
  timeout "$SESSION_TIMEOUT" claude -p "$prompt" -n "autopilot-P$p" \
    --output-format stream-json --verbose \
    --permission-mode acceptEdits \
    --allowedTools Read Edit Write Glob Grep Bash Agent \
    --disallowedTools "Bash(sudo:*)" "Bash(git push:*)" "Bash(git reset --hard:*)" \
      "Bash(git clean:*)" "Bash(git rebase:*)" "Bash(rm -rf:*)" "Bash(curl:*)" "Bash(wget:*)" WebFetch WebSearch \
    --add-dir "$HOME/.cargo/registry" \
    --append-system-prompt "$PREAMBLE" \
    >"$out" 2>"$out.err" &
  CHILD=$!
  wait "$CHILD"; rc=$?
  CHILD=""

  if finished "$n"; then
    log "P$p terminé. Résumé : $A/summaries/P$p.md"
    notify "P$p mergé sur main (pas de push)"
    fails[$n]=0
    continue
  fi

  # Pas fini : limite d'usage ?
  lim=$(limit_info "$out")
  if [[ -n "$lim" ]]; then
    reset=${lim%% *}; kind=${lim#* }
    now=$(date +%s)
    (( reset > now )) || reset=$((now + 1800))   # heure inconnue : réessaie dans 30 min
    if [[ "$kind" == seven_day* && "$WEEKLY_RESET" == stop ]]; then
      log "limite hebdomadaire atteinte, WEEKLY_RESET=stop : arrêt."; notify "limite hebdo atteinte, arrêt"; break
    fi
    log "limite d'usage ($kind). Attente jusqu'à $(date -d "@$((reset + 60))" '+%F %T')."
    notify "limite $kind atteinte, reprise à $(date -d "@$((reset + 60))" '+%H:%M')"
    wait_until $((reset + 60)) || { log "STOP pendant l'attente."; break; }
    continue   # ne compte pas comme un échec
  fi

  fails[$n]=$(( ${fails[$n]:-0} + 1 ))
  log "P$p non terminé (code $rc), échec ${fails[$n]}/$MAX_FAILS. stderr : $(head -c 300 "$out.err")"
  if (( fails[$n] >= MAX_FAILS )); then
    echo "P$p : $MAX_FAILS sessions sans finir. Voir $A/logs/." >"$A/BLOCKED"
  else
    sleep 60
  fi
done
log "autopilot arrêté."
