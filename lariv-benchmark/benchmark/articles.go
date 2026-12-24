package benchmark

import (
	"encoding/json"
	"errors"
	"net/http"
	"strconv"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"
	"github.com/lariv-in/lariv/core"
)

type article struct {
	ID        int64     `json:"id"`
	Title     string    `json:"title"`
	Content   string    `json:"content"`
	CreatedAt time.Time `json:"created_at"`
	UpdatedAt time.Time `json:"updated_at"`
}

type articleInput struct {
	Title   string `json:"title"`
	Content string `json:"content"`
}

func pgPool(app *core.App) (*pgxpool.Pool, error) {
	pool, ok := app.GetItem[*pgxpool.Pool]("db", "pg")
	if !ok || pool == nil {
		return nil, errors.New("db.pg pool not found on app bus")
	}
	return pool, nil
}

func writeJSON(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}

func makeListArticles(app *core.App) (http.Handler, error) {
	pool, err := pgPool(app)
	if err != nil {
		return nil, err
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		titleFilter := r.URL.Query().Get("title")
		var (
			rows pgx.Rows
			err  error
		)
		if titleFilter != "" {
			rows, err = pool.Query(r.Context(),
				`SELECT id, title, content, created_at, updated_at FROM benchmark.articles WHERE title ILIKE '%' || $1 || '%' ORDER BY id DESC LIMIT 50`,
				titleFilter)
		} else {
			rows, err = pool.Query(r.Context(),
				`SELECT id, title, content, created_at, updated_at FROM benchmark.articles ORDER BY id DESC LIMIT 50`)
		}
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		defer rows.Close()

		items := make([]article, 0, 50)
		for rows.Next() {
			var a article
			if err := rows.Scan(&a.ID, &a.Title, &a.Content, &a.CreatedAt, &a.UpdatedAt); err != nil {
				http.Error(w, err.Error(), http.StatusInternalServerError)
				return
			}
			items = append(items, a)
		}
		if err := rows.Err(); err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		writeJSON(w, http.StatusOK, items)
	}), nil
}

func makeCreateArticle(app *core.App) (http.Handler, error) {
	pool, err := pgPool(app)
	if err != nil {
		return nil, err
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var in articleInput
		if err := json.NewDecoder(r.Body).Decode(&in); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		var a article
		err := pool.QueryRow(r.Context(),
			`INSERT INTO benchmark.articles (title, content) VALUES ($1, $2) RETURNING id, title, content, created_at, updated_at`,
			in.Title, in.Content).Scan(&a.ID, &a.Title, &a.Content, &a.CreatedAt, &a.UpdatedAt)
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		writeJSON(w, http.StatusCreated, a)
	}), nil
}

func makeGetArticle(app *core.App) (http.Handler, error) {
	pool, err := pgPool(app)
	if err != nil {
		return nil, err
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		id, err := strconv.ParseInt(r.PathValue("id"), 10, 64)
		if err != nil {
			http.Error(w, "invalid id", http.StatusBadRequest)
			return
		}
		var a article
		err = pool.QueryRow(r.Context(),
			`SELECT id, title, content, created_at, updated_at FROM benchmark.articles WHERE id = $1`,
			id).Scan(&a.ID, &a.Title, &a.Content, &a.CreatedAt, &a.UpdatedAt)
		if errors.Is(err, pgx.ErrNoRows) {
			http.Error(w, "not found", http.StatusNotFound)
			return
		}
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		writeJSON(w, http.StatusOK, a)
	}), nil
}

func makeUpdateArticle(app *core.App) (http.Handler, error) {
	pool, err := pgPool(app)
	if err != nil {
		return nil, err
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		id, err := strconv.ParseInt(r.PathValue("id"), 10, 64)
		if err != nil {
			http.Error(w, "invalid id", http.StatusBadRequest)
			return
		}
		var in articleInput
		if err := json.NewDecoder(r.Body).Decode(&in); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		var a article
		err = pool.QueryRow(r.Context(),
			`UPDATE benchmark.articles SET title = $1, content = $2, updated_at = now() WHERE id = $3 RETURNING id, title, content, created_at, updated_at`,
			in.Title, in.Content, id).Scan(&a.ID, &a.Title, &a.Content, &a.CreatedAt, &a.UpdatedAt)
		if errors.Is(err, pgx.ErrNoRows) {
			http.Error(w, "not found", http.StatusNotFound)
			return
		}
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		writeJSON(w, http.StatusOK, a)
	}), nil
}

func makeDeleteArticle(app *core.App) (http.Handler, error) {
	pool, err := pgPool(app)
	if err != nil {
		return nil, err
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		id, err := strconv.ParseInt(r.PathValue("id"), 10, 64)
		if err != nil {
			http.Error(w, "invalid id", http.StatusBadRequest)
			return
		}
		tag, err := pool.Exec(r.Context(), `DELETE FROM benchmark.articles WHERE id = $1`, id)
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		if tag.RowsAffected() == 0 {
			http.Error(w, "not found", http.StatusNotFound)
			return
		}
		w.WriteHeader(http.StatusNoContent)
	}), nil
}

func makeTruncate(app *core.App) (http.Handler, error) {
	pool, err := pgPool(app)
	if err != nil {
		return nil, err
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if _, err := pool.Exec(r.Context(), `TRUNCATE TABLE benchmark.articles RESTART IDENTITY CASCADE`); err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		resetTaskStore()
		w.WriteHeader(http.StatusNoContent)
	}), nil
}
