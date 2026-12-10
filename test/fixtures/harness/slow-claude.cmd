@echo off
set HARNESS_FAKE_SLEEP_SECS=5
node "%~dp0fake-engine.mjs" %*
