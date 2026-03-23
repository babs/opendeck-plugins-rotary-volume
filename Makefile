TARGET ?= x86_64-unknown-linux-gnu
OUTPUT ?= dist
PLUGIN_UUID = info.degois.damien.opendeck.plugins.rotary-volume
PLUGIN_DIR = $(PLUGIN_UUID).sdPlugin
BINARY = rotary-volume

.PHONY: build clean install package

build:
	rm -rf $(OUTPUT)
	cargo build --release --target $(TARGET)
	cp -r assets $(OUTPUT)
	cp target/$(TARGET)/release/$(BINARY) $(OUTPUT)/$(BINARY)-$(TARGET)

clean:
	rm -rf $(OUTPUT) $(PLUGIN_UUID).zip
	cargo clean

install: build
	mkdir -p $(HOME)/.config/opendeck/plugins/$(PLUGIN_DIR)
	cp -r $(OUTPUT)/* $(HOME)/.config/opendeck/plugins/$(PLUGIN_DIR)/

package: build
	rm -rf $(PLUGIN_DIR) $(PLUGIN_UUID).zip
	cp -r $(OUTPUT) $(PLUGIN_DIR)
	zip -r $(PLUGIN_UUID).zip $(PLUGIN_DIR)
	rm -rf $(PLUGIN_DIR)
