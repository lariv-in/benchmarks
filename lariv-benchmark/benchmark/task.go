package benchmark

import (
	"io"
	"net/http"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"

	"github.com/lariv-in/lariv/core"
)

const (
	numTaskWorkers = 32
	numTaskShards  = 256
	taskShardMask  = numTaskShards - 1
	taskWorkerMask = numTaskWorkers - 1
	taskQueueSize  = 16384
)

type taskJob struct {
	id  uint64
	val int64
}

type taskEntry struct {
	result int64
	done   bool
}

type taskShard struct {
	mu sync.RWMutex
	m  map[uint64]taskEntry
	_  [64]byte // avoid false sharing between adjacent shard mutexes
}

var (
	taskSeq    atomic.Uint64
	taskShards [numTaskShards]taskShard
	taskQueues [numTaskWorkers]chan taskJob
	taskOnce   sync.Once
)

var pendingTaskJSON = []byte(`{"status":"pending"}`)

func initTaskWorkers() {
	taskOnce.Do(func() {
		for i := range taskShards {
			taskShards[i].m = make(map[uint64]taskEntry, 1024)
		}
		for i := range numTaskWorkers {
			ch := make(chan taskJob, taskQueueSize)
			taskQueues[i] = ch
			go func(jobs <-chan taskJob) {
				for job := range jobs {
					shard := &taskShards[job.id&taskShardMask]
					entry := taskEntry{result: job.val + 1, done: true}
					shard.mu.Lock()
					shard.m[job.id] = entry
					shard.mu.Unlock()
				}
			}(ch)
		}
	})
}

func resetTaskStore() {
	for i := range taskShards {
		shard := &taskShards[i]
		shard.mu.Lock()
		clear(shard.m)
		shard.mu.Unlock()
	}
}

func makeSubmitTask(*core.App) (http.Handler, error) {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var buf [64]byte
		n, err := io.ReadFull(io.LimitReader(r.Body, int64(len(buf))), buf[:])
		if err != nil && err != io.EOF && err != io.ErrUnexpectedEOF {
			http.Error(w, "invalid body", http.StatusBadRequest)
			return
		}
		val, err := strconv.ParseInt(strings.TrimSpace(string(buf[:n])), 10, 64)
		if err != nil {
			http.Error(w, "invalid integer payload", http.StatusBadRequest)
			return
		}

		id := taskSeq.Add(1)
		shard := &taskShards[id&taskShardMask]
		shard.mu.Lock()
		shard.m[id] = taskEntry{}
		shard.mu.Unlock()

		taskQueues[id&taskWorkerMask] <- taskJob{id: id, val: val}

		var out [20]byte
		w.Header().Set("Content-Type", "text/plain")
		w.WriteHeader(http.StatusOK)
		_, _ = w.Write(strconv.AppendUint(out[:0], id, 10))
	}), nil
}

func makeTaskStatus(*core.App) (http.Handler, error) {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		id, err := strconv.ParseUint(r.PathValue("id"), 10, 64)
		if err != nil {
			http.Error(w, "invalid task id", http.StatusBadRequest)
			return
		}
		shard := &taskShards[id&taskShardMask]
		shard.mu.RLock()
		entry, ok := shard.m[id]
		shard.mu.RUnlock()
		if !ok {
			http.Error(w, "task not found", http.StatusNotFound)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusOK)
		if !entry.done {
			_, _ = w.Write(pendingTaskJSON)
			return
		}
		var out [64]byte
		b := append(out[:0], `{"status":"completed","result":`...)
		b = strconv.AppendInt(b, entry.result, 10)
		b = append(b, '}')
		_, _ = w.Write(b)
	}), nil
}
