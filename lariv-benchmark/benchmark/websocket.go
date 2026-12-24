package benchmark

import (
	"encoding/json"
	"fmt"
	"net/http"

	"github.com/gorilla/websocket"
	"github.com/lariv-in/lariv/core"
)

type wsSmallResponse struct {
	Type      string `json:"type"`
	Timestamp int64  `json:"timestamp"`
	ClientID  string `json:"client_id"`
	Seq       int    `json:"seq"`
	Payload   string `json:"payload"`
}

type wsMetric struct {
	ID     int     `json:"id"`
	Name   string  `json:"name"`
	Value  float64 `json:"value"`
	Status string  `json:"status"`
}

type wsMediumResponse struct {
	Type      string            `json:"type"`
	Timestamp int64             `json:"timestamp"`
	Meta      map[string]string `json:"meta"`
	Metrics   []wsMetric        `json:"metrics"`
}

type wsAuthor struct {
	Name  string `json:"name"`
	Email string `json:"email"`
}

type wsRecord struct {
	ID     string   `json:"id"`
	Title  string   `json:"title"`
	Body   string   `json:"body"`
	Tags   []string `json:"tags"`
	Author wsAuthor `json:"author"`
}

type wsLargeResponse struct {
	Type         string     `json:"type"`
	SyncID       string     `json:"sync_id"`
	RecordsCount int        `json:"records_count"`
	Records      []wsRecord `json:"records"`
}

type wsRequest struct {
	Query string          `json:"query"`
	Data  json.RawMessage `json:"data"`
}

var (
	wsSmallResp  wsSmallResponse
	wsMediumResp wsMediumResponse
	wsLargeResp  wsLargeResponse
	wsUpgrader   = websocket.Upgrader{
		CheckOrigin: func(*http.Request) bool { return true },
	}
)

func init() {
	wsSmallResp = wsSmallResponse{
		Type:      "ping",
		Timestamp: 1783993200123,
		ClientID:  "client_8b31a",
		Seq:       1024,
		Payload:   "hello",
	}

	metrics := make([]wsMetric, 50)
	for i := range metrics {
		metrics[i] = wsMetric{
			ID:     i + 1,
			Name:   fmt.Sprintf("metric_name_indicator_%d", i),
			Value:  float64(i) * 1.5,
			Status: "ok",
		}
	}
	wsMediumResp = wsMediumResponse{
		Type:      "dashboard_update",
		Timestamp: 1783993200123,
		Meta: map[string]string{
			"session_id": "sess_812da1823abf",
			"user_role":  "editor",
			"version":    "1.4.0",
		},
		Metrics: metrics,
	}

	const dummyBody = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum."
	records := make([]wsRecord, 500)
	for i := range records {
		records[i] = wsRecord{
			ID:     fmt.Sprintf("rec_%04d", i+1),
			Title:  fmt.Sprintf("Random Article Title %04d", i+1),
			Body:   dummyBody,
			Tags:   []string{"performance", "benchmark", "websocket", "go"},
			Author: wsAuthor{Name: "Jane Doe", Email: "jane.doe@example.com"},
		}
	}
	wsLargeResp = wsLargeResponse{
		Type:         "bulk_sync",
		SyncID:       "sync_91238ba18",
		RecordsCount: 500,
		Records:      records,
	}
}

func makeWS(*core.App) (http.Handler, error) {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		conn, err := wsUpgrader.Upgrade(w, r, nil)
		if err != nil {
			return
		}
		defer conn.Close()

		for {
			_, msg, err := conn.ReadMessage()
			if err != nil {
				return
			}
			var req wsRequest
			if err := json.Unmarshal(msg, &req); err != nil {
				return
			}
			var (
				resp []byte
				merr error
			)
			switch req.Query {
			case "medium":
				resp, merr = json.Marshal(wsMediumResp)
			case "large":
				resp, merr = json.Marshal(wsLargeResp)
			default:
				resp, merr = json.Marshal(wsSmallResp)
			}
			if merr != nil {
				return
			}
			if err := conn.WriteMessage(websocket.TextMessage, resp); err != nil {
				return
			}
		}
	}), nil
}
