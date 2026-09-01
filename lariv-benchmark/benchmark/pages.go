package benchmark

import (
	"github.com/lariv-in/lariv"
	"github.com/lariv-in/lariv/components"
	"github.com/lariv-in/lariv/registry"
)

func pluginPages() lariv.PluginFeatures[components.PageInterface] {
	return lariv.PluginFeatures[components.PageInterface]{
		Entries: []registry.Pair[string, components.PageInterface]{
			{Key: "dummy_page", Value: DummyPage{}},
		},
	}
}

var (
	_ components.PageInterface   = DummyPage{}
	_ components.ParentInterface = DummyPage{}
	_ components.FormInterface   = DummyForm{}
)
