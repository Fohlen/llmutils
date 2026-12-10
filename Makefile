PREFIX ?= /usr/local
BINDIR ?= $(PREFIX)/bin
MANDIR ?= $(PREFIX)/share/man/man1

HTTP_BINS = lmodels lchat lembed ldecide
PLUMBING_BINS = ltext lthink lmeta lschema lmsg lattach lflags ltools lcalls
ALL_BINS = $(HTTP_BINS) $(PLUMBING_BINS)

.PHONY: build build-plumbing man install uninstall clean

build:
	cargo build --release --no-default-features --bins
	cargo build --release $(addprefix --bin ,$(HTTP_BINS))

build-plumbing:
	cargo build --release --no-default-features --bins

man:
	./scripts/build-man.sh

install: build man
	install -d "$(DESTDIR)$(BINDIR)" "$(DESTDIR)$(MANDIR)"
	for bin in $(ALL_BINS); do \
		install -m 755 "target/release/$$bin" "$(DESTDIR)$(BINDIR)/$$bin"; \
	done
	for page in man/*.1; do \
		install -m 644 "$$page" "$(DESTDIR)$(MANDIR)/$$(basename "$$page")"; \
	done

uninstall:
	for bin in $(ALL_BINS); do \
		rm -f "$(DESTDIR)$(BINDIR)/$$bin"; \
	done
	for bin in $(ALL_BINS); do \
		rm -f "$(DESTDIR)$(MANDIR)/$$bin.1"; \
	done

clean:
	cargo clean
	rm -f man/*.1
