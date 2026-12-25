import os
import signal
from collections.abc import Iterator
from typing import Any

import pytest

import nalix

# Python leaves Ctrl+C alone where the shell ignores it, as it does for jobs in the background. Some tests press it.
signal.signal(signal.SIGINT, signal.default_int_handler)

URLS: list[Any] = [os.environ[name] for name in ("NALIX_INTEROP_TCP", "NALIX_INTEROP_WS") if name in os.environ]


@pytest.fixture(params=URLS or [pytest.param("", marks=pytest.mark.skip("needs tests/with-interop-host.sh"))])
def url(request: pytest.FixtureRequest) -> str:
    return str(request.param)


@pytest.fixture
def session(url: str) -> Iterator[nalix.Session]:
    with nalix.Session(url, compression_threshold=1) as session:
        yield session
