package benchmark

import (
	"encoding/json"
	"net/http"

	"github.com/lariv-in/lariv/core"
)

type counterPayload struct {
	Counter int `json:"counter"`
}

func makeCounter(*core.App) (http.Handler, error) {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var p counterPayload
		if err := json.NewDecoder(r.Body).Decode(&p); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		p.Counter++
		writeJSON(w, http.StatusOK, p)
	}), nil
}
