# Read results.tsv from a single fresh test run. Counts alone can hide
# a missing guest when an unrelated check is added to the same suite.
BEGIN {
    FS = "\t"
    split("system.amd64 system.aarch64", suites, " ")
    split("hosted_std_net hosted_std hosted_c hosted_net hosted_fault.declined " \
          "hosted_fault.inherited hosted_fault.breakpoint toolchain_macros " \
          "toolchain_search_paths toolchain_cmake toolchain_build toolchain_elf " \
          "toolchain_cxx_dyn toolchain_c_static_pie toolchain_zero_cap " \
          "toolchain_idlc toolchain_process toolchain_pkgmake toolchain_sdk", probes, " ")
}
NF != 4 || $1 != "pass" || $2 !~ /^system\.(amd64|aarch64)$/ || !$3 || seen[$2, $3]++ {
    print "invalid or duplicate guest result at line " NR > "/dev/stderr"
    bad = 1
}
END {
    for (s in suites) for (p in probes) {
        if (!seen[suites[s], probes[p]]) {
            print "missing guest result", suites[s], probes[p] > "/dev/stderr"
            bad = 1
        }
    }
    exit bad
}
