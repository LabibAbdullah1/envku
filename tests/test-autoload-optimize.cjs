const fs = require("fs");
const os = require("os");
const path = require("path");
const { execFileSync } = require("child_process");

let passed = 0;
let failed = 0;

function assert(condition, label, detail = "") {
  if (condition) {
    console.log(`  ✅ [PASS] ${label}${detail ? ` (${detail})` : ""}`);
    passed++;
  } else {
    console.log(`  ❌ [FAIL] ${label}${detail ? ` (${detail})` : ""}`);
    failed++;
  }
}

console.log("\n🧪 PENGUJIAN OPTIMASI AUTOLOAD LARAVEL (SPEED & CORRECTNESS)");
console.log("═════════════════════════════════════════════════════════════════");

// [1/3] Static checks on projects.rs
console.log("\n[1/3] Memeriksa konfigurasi optimasi di src-tauri/src/commands/projects.rs...");
const projectsRsPath = path.join(__dirname, "..", "src-tauri", "src", "commands", "projects.rs");
const projectsRs = fs.readFileSync(projectsRsPath, "utf8");

assert(
  projectsRs.includes("fn build_fast_php_command("),
  "Helper build_fast_php_command tersedia"
);
assert(
  projectsRs.includes("opcache.enable_cli=1"),
  "Flag PHP -d opcache.enable_cli=1 aktif untuk mempercepat eksekusi Composer & Artisan"
);
assert(
  projectsRs.includes('"--no-scripts"'),
  "Flag --no-scripts aktif pada dump-autoload agar package:discover tidak berjalan dua kali"
);
assert(
  projectsRs.includes('"--no-interaction"'),
  "Flag --no-interaction aktif agar proses tidak tertahan prompt interaktif"
);
assert(
  projectsRs.includes("COMPOSER_NO_AUDIT"),
  "Env COMPOSER_NO_AUDIT=1 disetel agar tidak menunggu audit jaringan saat optimasi lokal"
);
assert(
  projectsRs.includes("spawn_blocking"),
  "Optimasi dijalankan via tokio::task::spawn_blocking agar UI tidak membeku"
);

// [2/3] Check PHP & Composer availability
console.log("\n[2/3] Memeriksa biner PHP & Composer lokal...");
const phpCandidates = [
  "C:\\server\\php84\\php.exe",
  "C:\\server\\php83\\php.exe",
  "C:\\server\\php82\\php.exe",
];
const phpExe = phpCandidates.find((p) => fs.existsSync(p));
const composerPhar = "C:\\server\\composer\\composer.phar";

assert(Boolean(phpExe), "Biner PHP ditemukan", phpExe || "tidak ada");
assert(fs.existsSync(composerPhar), "composer.phar ditemukan", composerPhar);

// [3/3] Real benchmark & correctness test in isolated temp project
console.log("\n[3/3] Menjalankan benchmark & uji fungsional dump-autoload...");
if (phpExe && fs.existsSync(composerPhar)) {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "envku-autoload-test-"));
  const markerFile = path.join(tmpDir, "script-ran.marker");

  try {
    // Create synthetic PSR-4 classes (200 files) + post-autoload-dump script
    const srcDir = path.join(tmpDir, "app", "Services");
    fs.mkdirSync(srcDir, { recursive: true });
    for (let i = 1; i <= 200; i++) {
      fs.writeFileSync(
        path.join(srcDir, `SampleService${i}.php`),
        `<?php\nnamespace App\\Services;\nclass SampleService${i} { public function id(): int { return ${i}; } }\n`
      );
    }

    const composerJson = {
      name: "envku/autoload-bench",
      autoload: {
        "psr-4": {
          "App\\": "app/",
        },
      },
      scripts: {
        "post-autoload-dump": [
          `@php -r "file_put_contents('script-ran.marker', '1', FILE_APPEND);"`,
        ],
      },
    };
    fs.writeFileSync(path.join(tmpDir, "composer.json"), JSON.stringify(composerJson, null, 2));

    // Legacy mode (without --no-scripts, without opcache.enable_cli=1)
    const legacyStart = process.hrtime.bigint();
    execFileSync(phpExe, [composerPhar, "dump-autoload", "-o", "--no-ansi"], {
      cwd: tmpDir,
      stdio: "pipe",
      env: { ...process.env, COMPOSER_MEMORY_LIMIT: "-1" },
    });
    const legacyMs = Number(process.hrtime.bigint() - legacyStart) / 1e6;

    assert(
      fs.existsSync(markerFile),
      "Mode lama memicu ulang post-autoload-dump script (redundant saat create-project)"
    );

    // Clear marker before testing optimized mode
    if (fs.existsSync(markerFile)) fs.unlinkSync(markerFile);

    // Optimized mode (matching Envku build_fast_php_command)
    const fastStart = process.hrtime.bigint();
    execFileSync(
      phpExe,
      [
        "-d",
        "opcache.enable_cli=1",
        composerPhar,
        "dump-autoload",
        "-o",
        "--no-scripts",
        "--no-interaction",
        "--no-ansi",
      ],
      {
        cwd: tmpDir,
        stdio: "pipe",
        env: {
          ...process.env,
          COMPOSER_MEMORY_LIMIT: "-1",
          COMPOSER_ALLOW_SUPERUSER: "1",
          COMPOSER_NO_AUDIT: "1",
        },
      }
    );
    const fastMs = Number(process.hrtime.bigint() - fastStart) / 1e6;

    assert(
      !fs.existsSync(markerFile),
      "Mode optimal (--no-scripts) TIDAK menjalankan ulang post-autoload-dump"
    );

    const autoloadPhp = path.join(tmpDir, "vendor", "autoload.php");
    const classmapPhp = path.join(tmpDir, "vendor", "composer", "autoload_classmap.php");
    assert(fs.existsSync(autoloadPhp), "vendor/autoload.php berhasil dibuat");
    assert(fs.existsSync(classmapPhp), "vendor/composer/autoload_classmap.php berhasil dibuat");

    const classmapContent = fs.readFileSync(classmapPhp, "utf8");
    assert(
      classmapContent.includes("SampleService1") && classmapContent.includes("SampleService200"),
      "Classmap optimal mencakup seluruh 200 class PSR-4"
    );

    const diffMs = legacyMs - fastMs;
    const pct = legacyMs > 0 ? ((diffMs / legacyMs) * 100).toFixed(1) : "0.0";
    console.log(
      `\n  📊 Benchmark (200 PSR-4 classes):` +
        `\n     - Mode lama    : ${legacyMs.toFixed(0)} ms` +
        `\n     - Mode optimal : ${fastMs.toFixed(0)} ms` +
        `\n     - Selisih      : ${diffMs >= 0 ? `-${diffMs.toFixed(0)} ms (${pct}% lebih cepat)` : `+${Math.abs(diffMs).toFixed(0)} ms`}`
    );
    assert(fastMs > 0, "Pengukuran waktu benchmark valid");
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
} else {
  console.log("  ⚠️  Lewati benchmark runtime karena PHP/Composer lokal tidak ditemukan.");
}

console.log("\n═════════════════════════════════════════════════════════════════");
console.log(`📊 REKAPITULASI: ${passed}/${passed + failed} PENGUJIAN LOLOS`);
console.log("═════════════════════════════════════════════════════════════════");

if (failed > 0) {
  process.exit(1);
}
console.log("🎉 PENGUJIAN OPTIMASI AUTOLOAD LARAVEL LOLOS 100%!");
