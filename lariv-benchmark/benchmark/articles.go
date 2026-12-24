package benchmark

import (
	"encoding/json"
	"errors"
	"log"
	"net/http"
	"strconv"
	"strings"
	"sync/atomic"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"
	"github.com/lariv-in/lariv/core"
	pgdblib "github.com/lariv-in/lariv/plugins/pgdb/lib"
)

var (
	articleID        = &pgdblib.Field[int64]{Column: "id", Required: true, HasDef: true}
	articleTitle     = &pgdblib.Field[string]{Column: "title", Required: true}
	articleContent   = &pgdblib.Field[string]{Column: "content", Required: true, HasDef: true}
	articleCreatedAt = &pgdblib.Field[time.Time]{Column: "created_at", Required: true, HasDef: true}
	articleUpdatedAt = &pgdblib.Field[time.Time]{Column: "updated_at", Required: true, HasDef: true}

	articleModel = &pgdblib.Model{
		Schema:             "benchmark",
		Table:              "articles",
		DefaultSearchField: "title",
		Fields: []pgdblib.ModelField{
			articleID,
			articleTitle,
			articleContent,
			articleCreatedAt,
			articleUpdatedAt,
		},
	}

	loggedFailures atomic.Int64
)

func logCrudFailure(op string, status int, id int64, err error) {
	if loggedFailures.Add(1) <= 25 {
		log.Printf("[crud-fail] op=%s status=%d id=%d err=%v", op, status, id, err)
	}
}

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

var luceneEscaper = strings.NewReplacer(
	`\`, `\\`, `+`, `\+`, `-`, `\-`, `&`, `\&`, `|`, `\|`, `!`, `\!`,
	`(`, `\(`, `)`, `\)`, `{`, `\{`, `}`, `\}`, `[`, `\[`, `]`, `\]`,
	`^`, `\^`, `"`, `\"`, `~`, `\~`, `*`, `\*`, `?`, `\?`, `:`, `\:`, `/`, `\/`,
)

func makeListArticles(app *core.App) (http.Handler, error) {
	pool, err := pgPool(app)
	if err != nil {
		return nil, err
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		q := articleModel.Select(articleID, articleTitle, articleContent, articleCreatedAt, articleUpdatedAt).
			OrderBy(articleID, pgdblib.Desc).
			Limit(50)

		if titleFilter := r.URL.Query().Get("title"); titleFilter != "" {
			pred, err := articleModel.EvaluateLucene("title:*" + luceneEscaper.Replace(titleFilter) + "*")
			if err != nil {
				logCrudFailure("list.lucene", http.StatusBadRequest, 0, err)
				http.Error(w, err.Error(), http.StatusBadRequest)
				return
			}
			q.Where(pred)
		}

		sqlStr, args, err := q.SQL()
		if err != nil {
			logCrudFailure("list.sql", http.StatusInternalServerError, 0, err)
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}

		rows, err := pool.Query(r.Context(), sqlStr, args...)
		if err != nil {
			logCrudFailure("list.query", http.StatusInternalServerError, 0, err)
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		defer rows.Close()

		items := make([]article, 0, 50)
		for rows.Next() {
			var a article
			if err := rows.Scan(&a.ID, &a.Title, &a.Content, &a.CreatedAt, &a.UpdatedAt); err != nil {
				logCrudFailure("list.scan", http.StatusInternalServerError, 0, err)
				http.Error(w, err.Error(), http.StatusInternalServerError)
				return
			}
			items = append(items, a)
		}
		if err := rows.Err(); err != nil {
			logCrudFailure("list.rows", http.StatusInternalServerError, 0, err)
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
			logCrudFailure("create.decode", http.StatusBadRequest, 0, err)
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		sqlStr, args, err := articleModel.Insert(
			articleTitle.Value(in.Title),
			articleContent.Value(in.Content),
		).Returning(articleID, articleTitle, articleContent, articleCreatedAt, articleUpdatedAt).SQL()
		if err != nil {
			logCrudFailure("create.sql", http.StatusInternalServerError, 0, err)
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		var a article
		if err := pool.QueryRow(r.Context(), sqlStr, args...).Scan(&a.ID, &a.Title, &a.Content, &a.CreatedAt, &a.UpdatedAt); err != nil {
			logCrudFailure("create.exec", http.StatusInternalServerError, 0, err)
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
			logCrudFailure("get.parse", http.StatusBadRequest, 0, err)
			http.Error(w, "invalid id", http.StatusBadRequest)
			return
		}
		sqlStr, args, err := articleModel.Select(articleID, articleTitle, articleContent, articleCreatedAt, articleUpdatedAt).
			Where(articleID.Eq(id)).SQL()
		if err != nil {
			logCrudFailure("get.sql", http.StatusInternalServerError, id, err)
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		var a article
		err = pool.QueryRow(r.Context(), sqlStr, args...).Scan(&a.ID, &a.Title, &a.Content, &a.CreatedAt, &a.UpdatedAt)
		if errors.Is(err, pgx.ErrNoRows) {
			logCrudFailure("get.notfound", http.StatusNotFound, id, err)
			http.Error(w, "not found", http.StatusNotFound)
			return
		}
		if err != nil {
			logCrudFailure("get.exec", http.StatusInternalServerError, id, err)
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
			logCrudFailure("update.parse", http.StatusBadRequest, 0, err)
			http.Error(w, "invalid id", http.StatusBadRequest)
			return
		}
		var in articleInput
		if err := json.NewDecoder(r.Body).Decode(&in); err != nil {
			logCrudFailure("update.decode", http.StatusBadRequest, id, err)
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		sqlStr, args, err := articleModel.Update(
			articleTitle.Value(in.Title),
			articleContent.Value(in.Content),
			articleUpdatedAt.Value(time.Now()),
		).Where(articleID.Eq(id)).
			Returning(articleID, articleTitle, articleContent, articleCreatedAt, articleUpdatedAt).SQL()
		if err != nil {
			logCrudFailure("update.sql", http.StatusInternalServerError, id, err)
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		var a article
		err = pool.QueryRow(r.Context(), sqlStr, args...).Scan(&a.ID, &a.Title, &a.Content, &a.CreatedAt, &a.UpdatedAt)
		if errors.Is(err, pgx.ErrNoRows) {
			logCrudFailure("update.notfound", http.StatusNotFound, id, err)
			http.Error(w, "not found", http.StatusNotFound)
			return
		}
		if err != nil {
			logCrudFailure("update.exec", http.StatusInternalServerError, id, err)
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
			logCrudFailure("delete.parse", http.StatusBadRequest, 0, err)
			http.Error(w, "invalid id", http.StatusBadRequest)
			return
		}
		sqlStr, args, err := articleModel.Delete().Where(articleID.Eq(id)).SQL()
		if err != nil {
			logCrudFailure("delete.sql", http.StatusInternalServerError, id, err)
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		tag, err := pool.Exec(r.Context(), sqlStr, args...)
		if err != nil {
			logCrudFailure("delete.exec", http.StatusInternalServerError, id, err)
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		if tag.RowsAffected() == 0 {
			logCrudFailure("delete.notfound", http.StatusNotFound, id, nil)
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
		if _, err := pool.Exec(r.Context(), `TRUNCATE TABLE `+articleModel.TableIdent()+` RESTART IDENTITY CASCADE`); err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		resetTaskStore()
		w.WriteHeader(http.StatusNoContent)
	}), nil
}
