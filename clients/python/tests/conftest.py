import os
from collections.abc import Iterator
from typing import Any

import pytest

import nalix

URLS: list[Any] = [os.environ[name] for name in ("NALIX_INTEROP_TCP", "NALIX_INTEROP_WS") if name in os.environ]


@pytest.fixture(params=URLS or [pytest.param("", marks=pytest.mark.skip("needs tests/with-interop-host.sh"))])
def url(request: pytest.FixtureRequest) -> str:
    return str(request.param)


@pytest.fixture
def session(url: str) -> Iterator[nalix.Session]:
    with nalix.Session(url, compression_threshold=1) as session:
        yield session
