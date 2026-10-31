# V-DPDMUX-3 discovery face (dpdmux-typestate task 8.2, bead
# dpaa2-controlplane-17y.20). Sourced by the generated V-DPDMUX-3.sh after
# its last step (the child dpni create) and before its teardown trap.
# Standing: the demux in the Linux root, unplugged, its uplink on dpmac.4;
# a scratch child; a dpni in that child. From the script: $OBJ_dpdmux_0,
# $OBJ_dpni_0, $RESULTS (and the --pool-record captures).
#
# Every answer here is either-way, so it is RECORDed, never predicted. The
# only judged lines ask whether the firmware's answer and the state it
# leaves agree (the V-DPDMUX-2 rev 5 rule): a discovery run fails on a
# lying exit, never on which way the board answered.
#
# This hook issues one connect and one disconnect and nothing else. It
# never destroys or re-creates (ADR-0003 §6, ADR-0008 §6-7) and never
# syncs: a post-disconnect sync invites the dpmac driver onto a just-freed
# port (bead dpaa2-controlplane-dbf.19). The generated EXIT trap tears down.
R="$RESULTS/controls.txt"

# The `connection:` token under `interface N:` in `dpdmux info`, or empty
# (dpdmux_commands.c print_dpdmux_endpoint; the V-DPDMUX-2 uplink.sh parser).
iface_conn() { # file interface_num
  awk -v want="interface $2:" '
    { line = $0; sub(/^[ \t]+/, "", line) }
    line == want { inb = 1; next }
    inb && line ~ /^interface / { inb = 0 }
    inb { c = line; if (sub(/^connection:[ \t]*/, "", c)) { print c; exit } }
  ' "$1"
}
# The MC status line restool prints to stderr on a refusal, or empty.
mc_status() { grep -o 'MC error:.*' "$1" | head -1; }
# The peer an `info` endpoint line names, or `none` when free.
peer() { # file
  e="$(grep '^endpoint:' "$1" | head -1)"
  case "$e" in
    *"No object associated"*|"") echo none ;;
    *) p="${e#endpoint: }"; echo "${p%%,*}" ;;
  esac
}

# Unknown 1 (docs/baseline/dpdmux.md) — the V4-CREATE pad experiment. Step 0
# was the suite's first dpdmux create: its exit and presence are the plan's
# step 0; this reads the object back so a create MC 10.39 took but misread
# shows as an undecodable or refused `info`.
restool dpdmux info "${OBJ_dpdmux_0}" > "$RESULTS/pad-info.txt" 2>&1
rc=$?
s="$(mc_status "$RESULTS/pad-info.txt")"
echo "RECORD unknown 1 (V4-CREATE pad): create exit $(cat "$RESULTS/step-0-exit.txt" 2>/dev/null), info exit $rc, info status ${s:-<none>}" | tee -a "$R"

# MC-global ledger delta across that one create: the pool rows read before
# step 0 against those read after it. Zero is a bankable verdict too.
diff "$RESULTS/pool-baseline.txt" "$RESULTS/step-0-pool.txt" > "$RESULTS/ledger-delta.txt" 2>&1
echo "RECORD MC-global ledger delta across the first dpdmux create: $(grep -c '^[<>]' "$RESULTS/ledger-delta.txt") changed row lines (ledger-delta.txt; none = zero delta)" | tee -a "$R"

# Deferred control 2 — downlink accept with the uplink populated, run
# CROSS-CONTAINER: the child's dpni onto interface 1, issued at the root
# ancestor, read back from both ends (design D9 of dpdmux-typestate: the
# witness topology's one unproven mechanism).
restool dprc connect dprc.1 --endpoint1="${OBJ_dpdmux_0}.1" --endpoint2="${OBJ_dpni_0}" > "$RESULTS/c2-connect.txt" 2>&1
rc=$?
s="$(mc_status "$RESULTS/c2-connect.txt")"
restool dpdmux info "${OBJ_dpdmux_0}" > "$RESULTS/c2-dpdmux-info.txt" 2>&1 || true
i0="$(iface_conn "$RESULTS/c2-dpdmux-info.txt" 0)"
i1="$(iface_conn "$RESULTS/c2-dpdmux-info.txt" 1)"
restool dpni info "${OBJ_dpni_0}" > "$RESULTS/c2-dpni-info.txt" 2>&1 || true
dep="$(peer "$RESULTS/c2-dpni-info.txt")"
echo "RECORD control 2 cross-container downlink connect: exit $rc, status ${s:-<none>}; interface 0 ${i0:-<none read>}, interface 1 ${i1:-<none read>}, dpni endpoint $dep" | tee -a "$R"
case "$i1" in dpni.*) i1_dpni=1 ;; *) i1_dpni=0 ;; esac
case "$dep" in "${OBJ_dpdmux_0}".*) dep_mux=1 ;; *) dep_mux=0 ;; esac
if { [ "$rc" = 0 ] && [ -z "$s" ] && [ "$i1_dpni" = 1 ] && [ "$dep_mux" = 1 ]; } || \
   { [ -n "$s" ] && [ "$i1" = none ] && [ "$dep" = none ]; }; then r=PASS; else r=FAIL; fi
echo "$r control 2: the firmware's answer and its two-ended state agree" | tee -a "$R"

# Deferred control 1 — the dpmac uplink disconnect, issued from the demux
# end as the adapter renders port 0 (the bare name). Banked either way: a
# clean disconnect upgrades the uplink row to severed-witness at the
# dpdmux-typestate task 9.1 sitting, a refusal keeps it destroy-only
# (design D3 of dpdmux-typestate).
restool dprc disconnect dprc.1 --endpoint="${OBJ_dpdmux_0}" > "$RESULTS/c1-disconnect.txt" 2>&1
rc=$?
s="$(mc_status "$RESULTS/c1-disconnect.txt")"
restool dpdmux info "${OBJ_dpdmux_0}" > "$RESULTS/c1-dpdmux-info.txt" 2>&1 || true
i0="$(iface_conn "$RESULTS/c1-dpdmux-info.txt" 0)"
restool dpmac info dpmac.4 > "$RESULTS/c1-dpmac-info.txt" 2>&1 || true
mep="$(peer "$RESULTS/c1-dpmac-info.txt")"
echo "RECORD control 1 uplink disconnect: exit $rc, status ${s:-<none>}; interface 0 after ${i0:-<none read>}, dpmac.4 endpoint $mep" | tee -a "$R"
if { [ "$rc" = 0 ] && [ -z "$s" ] && [ "$i0" = none ] && [ "$mep" = none ]; } || \
   { [ -n "$s" ] && [ "$i0" = dpmac.4 ]; }; then r=PASS; else r=FAIL; fi
echo "$r control 1: the firmware's answer and its two-ended state agree" | tee -a "$R"

echo; echo "discovery face: $(grep -c '^PASS ' "$R") PASS, $(grep -c '^FAIL ' "$R") FAIL, $(grep -c '^RECORD ' "$R") RECORD"
