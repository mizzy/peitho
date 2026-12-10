import PDFKit
import Foundation
for path in CommandLine.arguments.dropFirst() {
  guard let doc = PDFDocument(url: URL(fileURLWithPath: path)) else { print("cannot open \(path)"); continue }
  for i in 0..<doc.pageCount {
    let page = doc.page(at: i)!
    for a in page.annotations {
      if let u = a.url { print("page \(i+1): \(u.absoluteString)") }
      else if let act = a.action as? PDFActionURL, let u = act.url { print("page \(i+1): \(u.absoluteString)") }
    }
  }
}
