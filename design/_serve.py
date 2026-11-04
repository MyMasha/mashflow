import http.server, socketserver, functools, os

os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__))))
Handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=os.getcwd())
socketserver.ThreadingTCPServer.allow_reuse_address = True
socketserver.ThreadingTCPServer.daemon_threads = True
with socketserver.ThreadingTCPServer(("127.0.0.1", 8899), Handler) as httpd:
    httpd.serve_forever()
