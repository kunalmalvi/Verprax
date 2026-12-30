#!/bin/sh
# Runs verprax on a tiny project in each language and checks the verdict.
# Every change adds `double` (tested) and `half` (not tested by anything), so the
# expected answer is always: double PROVEN, half UNPROVEN.
#
#   VERPRAX_BIN=target/release/verprax sh tests/languages.sh [language ...]
set -eu
VERPRAX="${VERPRAX_BIN:-verprax}"
case "$VERPRAX" in /*) ;; *) VERPRAX="$PWD/$VERPRAX" ;; esac
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

start() {
  rm -rf "${work:?}/$1"
  mkdir -p "$work/$1"
  cd "$work/$1"
  git init -q
  git config user.email ci@example.com
  git config user.name ci
}

commit() {
  git add -A
  git commit -qm base
}

# expect <language> <verprax args...>
# One block must be proven, and the only task must be to test `half`.
expect() {
  name=$1
  shift
  status=0
  out="$("$VERPRAX" -q --json result.json "$@" 2>&1)" || status=$?
  if [ "$status" = 1 ] &&
    grep -q '"status":"PROVEN"' result.json &&
    grep -qi 'Add a test that fails without [^"]*half' result.json &&
    ! grep -qiE 'fails without [^"]*(double|twice)' result.json; then
    echo "ok   $name"
  else
    echo "FAIL $name (exit $status)"
    echo "$out"
    failures=$((failures + 1))
  fi
}

python_case() {
  start python
  printf 'def add(a, b):\n    return a + b\n' > calc.py
  printf 'import unittest\nimport calc\n\n\nclass T(unittest.TestCase):\n    def test_add(self):\n        self.assertEqual(calc.add(2, 3), 5)\n' > test_calc.py
  commit
  printf '\n\ndef double(x):\n    return x * 2\n\n\ndef half(x):\n    return x / 2\n' >> calc.py
  printf '\n    def test_double(self):\n        self.assertEqual(calc.double(4), 8)\n' >> test_calc.py
  expect python -- python3 -m unittest -q
}

node_case() {
  start node
  printf 'exports.add = (a, b) => a + b;\n' > calc.js
  mkdir test
  printf 'const test = require("node:test");\nconst assert = require("node:assert");\nconst calc = require("../calc.js");\ntest("add", () => assert.strictEqual(calc.add(2, 3), 5));\n' > test/calc.test.js
  commit
  printf '\nexports.double = (x) => x * 2;\n\nexports.half = (x) => x / 2;\n' >> calc.js
  printf 'test("double", () => assert.strictEqual(calc.double(4), 8));\n' >> test/calc.test.js
  expect node -- node --test
}

go_case() {
  start go
  printf 'module sample\n\ngo 1.21\n' > go.mod
  printf 'package sample\n\nfunc Add(a, b int) int {\n\treturn a + b\n}\n' > calc.go
  printf 'package sample\n\nimport "testing"\n\nfunc TestAdd(t *testing.T) {\n\tif Add(2, 3) != 5 {\n\t\tt.Fatal("add")\n\t}\n}\n' > calc_test.go
  commit
  printf '\nfunc Double(x int) int {\n\treturn x * 2\n}\n\nfunc Half(x int) int {\n\treturn x / 2\n}\n' >> calc.go
  printf '\nfunc TestDouble(t *testing.T) {\n\tif Double(4) != 8 {\n\t\tt.Fatal("double")\n\t}\n}\n' >> calc_test.go
  expect go -- go test ./...
}

rust_case() {
  start rust
  printf '[package]\nname = "sample"\nversion = "0.1.0"\nedition = "2021"\n' > Cargo.toml
  printf '/target\nCargo.lock\n' > .gitignore
  mkdir src tests
  printf 'pub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n' > src/lib.rs
  printf '#[test]\nfn adds() {\n    assert_eq!(sample::add(2, 3), 5);\n}\n' > tests/calc.rs
  commit
  printf '\npub fn double(x: u32) -> u32 {\n    x * 2\n}\n\npub fn half(x: u32) -> u32 {\n    x / 2\n}\n' >> src/lib.rs
  printf '\n#[test]\nfn doubles() {\n    assert_eq!(sample::double(4), 8);\n}\n' >> tests/calc.rs
  expect rust -- cargo test --offline -q
}

java_case() {
  start java
  mkdir src tests
  printf 'public class Calc {\n    static int add(int a, int b) {\n        return a + b;\n    }\n}\n' > src/Calc.java
  printf 'public class CalcTest {\n    public static void main(String[] args) {\n        if (Calc.add(2, 3) != 5) throw new AssertionError("add");\n    }\n}\n' > tests/CalcTest.java
  commit
  printf 'public class Calc {\n    static int add(int a, int b) {\n        return a + b;\n    }\n\n    static int doubled(int x) {\n        return x * 2;\n    }\n\n    static int half(int x) {\n        return x / 2;\n    }\n}\n' > src/Calc.java
  printf 'public class CalcTest {\n    public static void main(String[] args) {\n        if (Calc.add(2, 3) != 5) throw new AssertionError("add");\n        if (Calc.doubled(4) != 8) throw new AssertionError("doubled");\n    }\n}\n' > tests/CalcTest.java
  expect java --build 'javac -d out src/Calc.java' -- sh -c 'javac -d out src/Calc.java tests/CalcTest.java && java -cp out CalcTest'
}

ruby_case() {
  start ruby
  mkdir lib test
  printf 'def add(a, b)\n  a + b\nend\n' > lib/calc.rb
  printf 'require "minitest/autorun"\nrequire "calc"\n\nclass CalcTest < Minitest::Test\n  def test_add\n    assert_equal 5, add(2, 3)\n  end\nend\n' > test/calc_test.rb
  commit
  printf '\ndef double(x)\n  x * 2\nend\n\ndef half(x)\n  x / 2\nend\n' >> lib/calc.rb
  printf '\nclass DoubleTest < Minitest::Test\n  def test_double\n    assert_equal 8, double(4)\n  end\nend\n' >> test/calc_test.rb
  expect ruby -- ruby -Ilib test/calc_test.rb
}

php_case() {
  start php
  mkdir src tests
  printf '<?php\nfunction add($a, $b) {\n    return $a + $b;\n}\n' > src/calc.php
  printf '<?php\nrequire __DIR__ . "/../src/calc.php";\nif (add(2, 3) !== 5) {\n    exit(1);\n}\n' > tests/calc_test.php
  commit
  printf '\nfunction double_it($x) {\n    return $x * 2;\n}\n\nfunction half($x) {\n    return $x / 2;\n}\n' >> src/calc.php
  printf 'if (double_it(4) !== 8) {\n    exit(1);\n}\n' >> tests/calc_test.php
  expect php -- php tests/calc_test.php
}

cpp_case() {
  start cpp
  mkdir tests
  printf 'int add(int a, int b) {\n    return a + b;\n}\n' > calc.cpp
  printf 'int add(int a, int b);\n\nint main() {\n    return add(2, 3) == 5 ? 0 : 1;\n}\n' > tests/calc_test.cpp
  commit
  printf '\nint twice(int x) {\n    return x * 2;\n}\n\nint half(int x) {\n    return x / 2;\n}\n' >> calc.cpp
  printf 'int add(int a, int b);\nint twice(int x);\n\nint main() {\n    return add(2, 3) == 5 && twice(4) == 8 ? 0 : 1;\n}\n' > tests/calc_test.cpp
  expect cpp --build 'g++ -fsyntax-only calc.cpp' -- sh -c 'g++ -o calc_test calc.cpp tests/calc_test.cpp && ./calc_test'
}

[ $# -gt 0 ] || set -- python node go rust java ruby php cpp
for language in "$@"; do
  "${language}_case"
done
[ "$failures" = 0 ]
