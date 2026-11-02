package goside

import (
	"context"
	"sync"

	"github.com/jackc/pgx/v5"
)

// Listener is a connection of its own that LISTENs on one channel. A
// notification waits on the server for the listener's next Wait.
type Listener struct {
	mu     sync.Mutex
	conn   *pgx.Conn
	closed bool
}

// Notice is a notification, or the failure of waiting for one.
type Notice struct {
	Channel string
	Payload string
	Failure Failure
}

// Listen opens a connection to the database at url and LISTENs on channel.
func Listen(ctx context.Context, url, channel string) (*Listener, error) {
	config, err := pgx.ParseConfig(url)
	if err != nil {
		return nil, err
	}
	keepOnCancel(&config.Config)
	conn, err := pgx.ConnectConfig(ctx, config)
	if err != nil {
		return nil, err
	}
	if _, err := conn.Exec(ctx, "LISTEN "+pgx.Identifier{channel}.Sanitize()); err != nil {
		conn.Close(context.Background())
		return nil, err
	}
	return &Listener{conn: conn}, nil
}

// Wait answers the next notification, waiting for one until the calling
// task's context ends.
func Wait(ctx context.Context, l *Listener) Notice {
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.closed {
		return Notice{Failure: Failure{Kind: FailClosed}}
	}
	n, err := l.conn.WaitForNotification(ctx)
	if err != nil {
		return Notice{Failure: failure(ctx, err)}
	}
	return Notice{Channel: n.Channel, Payload: n.Payload}
}

// CloseListener closes the listener's connection. Closing it again does
// nothing.
func CloseListener(l *Listener) Failure {
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.closed {
		return Failure{}
	}
	l.closed = true
	if err := l.conn.Close(context.Background()); err != nil {
		return Failure{Kind: FailConnection, Message: err.Error()}
	}
	return Failure{}
}
