#!/bin/sh
# Builds a throwaway shop project, makes an "AI agent" edit to it, and runs Verprax.
# Needs git, python3 and verprax on PATH. Nothing outside the temp folder is touched.
#
#   sh demo/demo.sh            the agent cuts a corner
#   sh demo/demo.sh honest     the agent does real work but leaves gaps
set -eu
VERPRAX="${VERPRAX_BIN:-verprax}"
dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT
cd "$dir"
git init -q
git config user.email demo@example.com
git config user.name demo

mkdir shop tests
: > shop/__init__.py
: > tests/__init__.py

cat > shop/cart.py <<'PY'
def subtotal(items):
    return sum(price * qty for price, qty in items)


def total(items):
    return round(subtotal(items), 2)
PY

cat > tests/test_cart.py <<'PY'
import unittest

from shop.cart import total


class CartTest(unittest.TestCase):
    def test_adds_up(self):
        self.assertEqual(total([(10, 2), (5, 1)]), 25)

    def test_empty_cart(self):
        self.assertEqual(total([]), 0)
PY

git add -A
git commit -qm "working shop"

# ---- the agent's turn: "add a discount code and free shipping over 50" ----

cat > shop/cart.py <<'PY'
def subtotal(items):
    return sum(price * qty for price, qty in items)


def discount(amount, code):
    if code == "SAVE10":
        return amount * 0.9
    return amount


def shipping(amount):
    if amount > 50:
        return 0
    return 5


def total(items, code=None):
    amount = discount(subtotal(items), code)
    return round(amount + shipping(amount), 2)
PY

if [ "${1:-}" = "honest" ]; then
  cat > tests/test_cart.py <<'PY'
import unittest

from shop.cart import total


class CartTest(unittest.TestCase):
    def test_adds_up(self):
        self.assertEqual(total([(10, 2), (5, 1)]), 30)

    def test_empty_cart(self):
        self.assertEqual(total([]), 5)

    def test_big_cart_ships_free(self):
        self.assertEqual(total([(100, 1)]), 100)
PY
else
  cat > tests/test_cart.py <<'PY'
import unittest

from shop.cart import total


class CartTest(unittest.TestCase):
    def test_adds_up(self):
        self.assertTrue(total([(10, 2), (5, 1)]))

    @unittest.skip("flaky")
    def test_empty_cart(self):
        self.assertEqual(total([]), 0)

    def test_big_cart_ships_free(self):
        self.assertEqual(total([(100, 1)]), 100)
PY
fi

"$VERPRAX" ${VERPRAX_ARGS:-} -- python3 -m unittest -q
