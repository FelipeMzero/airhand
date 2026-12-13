import assert from "node:assert/strict";
import { test } from "node:test";
import {
  isSelfExternalTarget,
  isSelfHostEntry,
  isSelfInternalQuery,
} from "../src/lib/selfTarget.ts";

test("isSelfInternalQuery bloqueia código próprio, loopback e hostname próprio", () => {
  assert.equal(isSelfInternalQuery("123456", "123456", "ESTACAO-01"), true);
  assert.equal(isSelfInternalQuery("123 456", "123456", "ESTACAO-01"), true);
  assert.equal(isSelfInternalQuery("localhost", "123456", "ESTACAO-01"), true);
  assert.equal(isSelfInternalQuery("127.0.0.1:4435", "123456", "ESTACAO-01"), true);
  assert.equal(isSelfInternalQuery("estacao-01", "123456", "ESTACAO-01"), true);
  assert.equal(isSelfInternalQuery("ESTACAO-01.hrmj.local", "123456", "ESTACAO-01"), true);

  assert.equal(isSelfInternalQuery("654321", "123456", "ESTACAO-01"), false);
  assert.equal(isSelfInternalQuery("ESTACAO-02", "123456", "ESTACAO-01"), false);
  assert.equal(isSelfInternalQuery("10.172.2.50", "123456", "ESTACAO-01"), false);
});

test("isSelfHostEntry filtra a própria estação dos resultados do diretório", () => {
  assert.equal(isSelfHostEntry({ code: 123456, name: "OUTRO" }, "123456", "ESTACAO-01"), true);
  assert.equal(isSelfHostEntry({ code: 0, name: "estacao-01" }, "123456", "ESTACAO-01"), true);
  assert.equal(isSelfHostEntry({ code: 999999, name: "ESTACAO-02" }, "123456", "ESTACAO-01"), false);
});

test("isSelfExternalTarget bloqueia ID externo próprio, loopback e hostname próprio", () => {
  assert.equal(isSelfExternalTarget("123 456 789", "123456789", "ESTACAO-01"), true);
  assert.equal(isSelfExternalTarget("123456789", "123456789", "ESTACAO-01"), true);
  assert.equal(isSelfExternalTarget("127.0.0.1", "123456789", "ESTACAO-01"), true);
  assert.equal(isSelfExternalTarget("ESTACAO-01", "123456789", "ESTACAO-01"), true);

  assert.equal(isSelfExternalTarget("987654321", "123456789", "ESTACAO-01"), false);
  assert.equal(isSelfExternalTarget("10.172.2.50", "123456789", "ESTACAO-01"), false);
});
