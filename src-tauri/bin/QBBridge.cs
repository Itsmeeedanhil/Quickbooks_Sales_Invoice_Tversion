using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Xml;

[assembly: AssemblyTitle("QBSI QuickBooks Bridge")]
[assembly: AssemblyDescription("32-bit QuickBooks Desktop Connector for QBSI")]
[assembly: AssemblyCompany("Custom QBSI Solutions")]
[assembly: AssemblyProduct("QBSI")]
[assembly: AssemblyCopyright("Copyright (c) 2026 Custom QBSI Solutions")]
[assembly: AssemblyVersion("1.0.0.0")]
[assembly: AssemblyFileVersion("1.0.0.0")]
[assembly: ComVisible(false)]

namespace QBBridge
{
    public class InvoiceLineItemDto
    {
        public double quantity = 0.0;
        public string description = "";
        public string salesrep = "";
        public string itemName = "";
        public string tax = "";
        public string unitOfMeasure = "";
        public string expirationDate = "";
        public string skuCode = "";
        public string taxesName = "";
        public double rate = 0.0;
        public double amount = 0.0;
        public double totalAmount = 0.0;
        public double salesTaxTotal = 0.0;
        public string serviceDate = "";
    }

    public class InvoiceDataDto
    {
        public string refNumber = "";
        public string tinNo = "";
        public string customerName = "";
        public string poNumber = "";
        public string drNo = "";
        public string pwdNo = "";
        public string soNumber = "";
        public string businessStyle = "";
        public string storeCode = "";
        public string jobOrderNo = "";
        public string attention = "";
        public string billAddress1 = "";
        public string billAddress2 = "";
        public string billAddress3 = "";
        public string billAddress4 = "";
        public string billAddress5 = "";
        public string shipAddress1 = "";
        public string shipAddress2 = "";
        public string shipAddress3 = "";
        public string shipAddress4 = "";
        public string shipAddress5 = "";
        public string txnDate = "";
        public string dueDate = "";
        public string terms = "";
        public string salesrep = "";
        public string taxesName = "";
        public double subtotal = 0.0;
        public double salesTaxTotal = 0.0;
        public double totalAmount = 0.0;
        public double balanceRemaining = 0.0;
        public List<InvoiceLineItemDto> lineItems = new List<InvoiceLineItemDto>();
        public Dictionary<string, string> customFields = new Dictionary<string, string>();
    }

    public class TransferInventoryLineDto
    {
        public string itemRefListId = "";
        public double quantityTransfer = 0.0;
        public double salesPrice = 0.0;
        public string itemDescription = "";
        public string baseUnitName = "";
        public double averageCost = 0.0;
        public double amount = 0.0;
        public string siteListId = "";
        public string siteName = "";
        public string siteDescription = "";
        public string siteAddr1 = "";
        public string siteAddr2 = "";
        public string siteAddr3 = "";
        public string siteAddr4 = "";
        public string siteAddr5 = "";
        public string expirationDate = "";
    }

    public class TransferInventoryDto
    {
        public string txnId = "";
        public string refNumber = "";
        public string txnDate = "";
        public List<TransferInventoryLineDto> lines = new List<TransferInventoryLineDto>();
    }

    public class BridgeResponse
    {
        public bool success = false;
        public string error = "";
        public List<InvoiceDataDto> invoices = new List<InvoiceDataDto>();
        public List<TransferInventoryDto> transfers = new List<TransferInventoryDto>();
    }

    /// <summary>
    /// Connects directly to QuickBooks Desktop's built-in QBXMLRP2.RequestProcessor COM server
    /// via 32-bit x86 STA late-binding (matching VoucherPRO's proven architecture) so no separate
    /// QBFC installer is required on client PCs and 64-bit Tauri never touches 32-bit QB COM in-process.
    /// </summary>
    public class QbXmlSession : IDisposable
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct NativeMsg
        {
            public IntPtr hwnd;
            public uint message;
            public IntPtr wParam;
            public IntPtr lParam;
            public uint time;
            public int ptX;
            public int ptY;
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern bool PeekMessageW(out NativeMsg lpMsg, IntPtr hWnd, uint wMsgFilterMin, uint wMsgFilterMax, uint wRemoveMsg);

        [DllImport("user32.dll")]
        private static extern bool TranslateMessage(ref NativeMsg lpMsg);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern IntPtr DispatchMessageW(ref NativeMsg lpMsg);

        private const uint PM_REMOVE = 0x0001;

        private object _rp = null;
        private Type _rpType = null;
        private string _ticket = null;
        private bool _connOpen = false;
        private bool _disposed = false;

        private static void PumpStaMessages()
        {
            try
            {
                NativeMsg msg;
                while (PeekMessageW(out msg, IntPtr.Zero, 0, 0, PM_REMOVE))
                {
                    TranslateMessage(ref msg);
                    DispatchMessageW(ref msg);
                }
            }
            catch { }
        }

        public void Open(string appName, bool singleUser)
        {
            PumpStaMessages();

            string[] progIds = new string[]
            {
                "QBXMLRP2.RequestProcessor.2",
                "QBXMLRP2.RequestProcessor.1",
                "QBXMLRP2.RequestProcessor"
            };

            foreach (string progId in progIds)
            {
                _rpType = Type.GetTypeFromProgID(progId, false);
                if (_rpType != null)
                {
                    try
                    {
                        _rp = Activator.CreateInstance(_rpType);
                        if (_rp != null) break;
                    }
                    catch { _rp = null; }
                }
            }

            if (_rp == null)
            {
                throw new Exception("QuickBooks Desktop RequestProcessor (QBXMLRP2) is not registered on this PC. Make sure QuickBooks Desktop is installed.");
            }

            // localQBD = 1 (fallback to OpenConnection if OpenConnection2 is unavailable)
            try
            {
                _rpType.InvokeMember(
                    "OpenConnection2",
                    BindingFlags.InvokeMethod,
                    null,
                    _rp,
                    new object[] { "", appName, 1 }
                );
            }
            catch
            {
                _rpType.InvokeMember(
                    "OpenConnection",
                    BindingFlags.InvokeMethod,
                    null,
                    _rp,
                    new object[] { "", appName }
                );
            }
            _connOpen = true;
            PumpStaMessages();

            // 0 = qbFileOpenSingleUser, 2 = qbFileOpenDoNotCare
            int fileMode = singleUser ? 0 : 2;
            object ticketObj = _rpType.InvokeMember(
                "BeginSession",
                BindingFlags.InvokeMethod,
                null,
                _rp,
                new object[] { "", fileMode }
            );
            _ticket = ticketObj != null ? ticketObj.ToString() : "";
            PumpStaMessages();
        }

        public XmlDocument ProcessRequest(string innerRequestsXml)
        {
            PumpStaMessages();
            string fullXml =
                "<?xml version=\"1.0\" encoding=\"utf-8\"?>" +
                "<?qbxml version=\"13.0\"?>" +
                "<QBXML><QBXMLMsgsRq onError=\"continueOnError\">" +
                innerRequestsXml +
                "</QBXMLMsgsRq></QBXML>";

            object respObj = _rpType.InvokeMember(
                "ProcessRequest",
                BindingFlags.InvokeMethod,
                null,
                _rp,
                new object[] { _ticket, fullXml }
            );

            PumpStaMessages();

            string respXml = respObj != null ? respObj.ToString() : "";
            XmlDocument doc = new XmlDocument();
            if (!string.IsNullOrEmpty(respXml))
            {
                doc.LoadXml(respXml);
            }
            return doc;
        }

        public void Close()
        {
            if (_disposed) return;
            _disposed = true;

            try
            {
                PumpStaMessages();

                if (_rp != null && _rpType != null)
                {
                    if (!string.IsNullOrEmpty(_ticket))
                    {
                        string ticketToEnd = _ticket;
                        _ticket = null;
                        try
                        {
                            _rpType.InvokeMember("EndSession", BindingFlags.InvokeMethod, null, _rp, new object[] { ticketToEnd });
                        }
                        catch (Exception ex)
                        {
                            try { Console.Error.WriteLine("EndSession warning: " + ex.Message); } catch { }
                        }
                        PumpStaMessages();
                    }

                    if (_connOpen)
                    {
                        _connOpen = false;
                        try
                        {
                            _rpType.InvokeMember("CloseConnection", BindingFlags.InvokeMethod, null, _rp, null);
                        }
                        catch
                        {
                            try
                            {
                                _rpType.InvokeMember("CloseConnection", BindingFlags.InvokeMethod, null, _rp, new object[0]);
                            }
                            catch (Exception ex)
                            {
                                try { Console.Error.WriteLine("CloseConnection warning: " + ex.Message); } catch { }
                            }
                        }
                        PumpStaMessages();
                    }

                    try
                    {
                        if (Marshal.IsComObject(_rp))
                        {
                            Marshal.FinalReleaseComObject(_rp);
                        }
                    }
                    catch { }
                    _rp = null;
                }
            }
            catch { }

            try
            {
                GC.Collect();
                GC.WaitForPendingFinalizers();
                GC.Collect();
                for (int i = 0; i < 6; i++)
                {
                    PumpStaMessages();
                    Thread.Sleep(25);
                }
            }
            catch { }
        }

        public void Dispose()
        {
            Close();
        }
    }

    class Program
    {
        [STAThread]
        static int Main(string[] args)
        {
            Console.OutputEncoding = Encoding.UTF8;
            if (args.Length < 1)
            {
                PrintJson(new BridgeResponse
                {
                    success = false,
                    error = "Usage: QBBridge.exe <query_invoice|query_transfer|reauthorize> [refNumber] [client] [fallbackSo]"
                });
                return 1;
            }

            string action = args[0].Trim().ToLowerInvariant();
            string refNumber = args.Length > 1 ? args[1].Trim() : "";
            string client = args.Length > 2 ? args[2].Trim() : "Enclosure";
            bool fallbackSo = args.Length > 3 && args[3].Trim().Equals("true", StringComparison.OrdinalIgnoreCase);

            try
            {
                if (action == "reauthorize")
                {
                    string appName = "Quickbooks Collection Receipt " + DateTime.UtcNow.Ticks;
                    using (QbXmlSession session = new QbXmlSession())
                    {
                        session.Open(appName, true);
                    }
                    PrintJson(new BridgeResponse { success = true });
                    return 0;
                }

                if (string.IsNullOrEmpty(refNumber))
                {
                    PrintJson(new BridgeResponse { success = false, error = "Reference number is required." });
                    return 1;
                }

                if (action == "query_transfer")
                {
                    List<TransferInventoryDto> transfers;
                    using (QbXmlSession session = new QbXmlSession())
                    {
                        session.Open("QBSI", false);
                        transfers = QueryTransfers(session, refNumber);
                        session.Close();
                    }
                    PrintJson(new BridgeResponse
                    {
                        success = true,
                        transfers = transfers
                    });
                    return 0;
                }

                if (action == "query_invoice")
                {
                    string appName = string.Equals(client, "IVP", StringComparison.OrdinalIgnoreCase)
                        ? "Quickbooks Collection Receipt v3"
                        : "QBSI";

                    List<InvoiceDataDto> invoices;
                    using (QbXmlSession session = new QbXmlSession())
                    {
                        session.Open(appName, false);
                        invoices = QueryInvoices(session, refNumber);
                        if (invoices.Count == 0 && fallbackSo)
                        {
                            invoices = QuerySalesOrders(session, refNumber);
                        }
                        session.Close();
                    }
                    PrintJson(new BridgeResponse
                    {
                        success = true,
                        invoices = invoices
                    });
                    return 0;
                }

                PrintJson(new BridgeResponse { success = false, error = "Unsupported action: " + action });
                return 1;
            }
            catch (TargetInvocationException tex)
            {
                string msg = tex.InnerException != null ? tex.InnerException.Message : tex.Message;
                PrintJson(new BridgeResponse
                {
                    success = false,
                    error = msg
                });
                return 1;
            }
            catch (Exception ex)
            {
                PrintJson(new BridgeResponse
                {
                    success = false,
                    error = ex.Message
                });
                return 1;
            }
        }

        static string GetNodeText(XmlNode parent, string xpath)
        {
            if (parent == null) return "";
            XmlNode n = parent.SelectSingleNode(xpath);
            return n != null && n.InnerText != null ? n.InnerText.Trim() : "";
        }

        static double GetNodeDouble(XmlNode parent, string xpath)
        {
            string s = GetNodeText(parent, xpath);
            if (string.IsNullOrEmpty(s)) return 0.0;
            double v;
            if (double.TryParse(s, NumberStyles.Any, CultureInfo.InvariantCulture, out v))
                return v;
            return 0.0;
        }

        static string FormatQbDate(string rawDate)
        {
            if (string.IsNullOrEmpty(rawDate)) return "";
            DateTime dt;
            if (DateTime.TryParseExact(rawDate, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out dt) ||
                DateTime.TryParse(rawDate, CultureInfo.InvariantCulture, DateTimeStyles.None, out dt))
            {
                return dt.ToString("MM/dd/yyyy", CultureInfo.InvariantCulture);
            }
            return rawDate;
        }

        static string EscapeXml(string s)
        {
            if (string.IsNullOrEmpty(s)) return "";
            return s.Replace("&", "&amp;")
                    .Replace("<", "&lt;")
                    .Replace(">", "&gt;")
                    .Replace("\"", "&quot;")
                    .Replace("'", "&apos;");
        }

        static string NormalizeFieldKey(string k)
        {
            if (string.IsNullOrEmpty(k)) return "";
            StringBuilder sb = new StringBuilder(k.Length);
            for (int i = 0; i < k.Length; i++)
            {
                char c = k[i];
                if (c != ' ' && c != '.' && c != '#' && c != '_')
                {
                    sb.Append(char.ToLowerInvariant(c));
                }
            }
            return sb.ToString();
        }

        static string LookupCustomField(Dictionary<string, string> map, params string[] keys)
        {
            foreach (string target in keys)
            {
                string normTarget = NormalizeFieldKey(target);
                foreach (KeyValuePair<string, string> kv in map)
                {
                    if (NormalizeFieldKey(kv.Key) == normTarget)
                    {
                        return kv.Value ?? "";
                    }
                }
            }
            return "";
        }

        static Dictionary<string, string> FetchCustomerCustomFields(QbXmlSession session, string customerListId)
        {
            var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            if (string.IsNullOrEmpty(customerListId)) return map;

            try
            {
                XmlDocument doc = session.ProcessRequest(
                    "<CustomerQueryRq>" +
                    "<ListID>" + EscapeXml(customerListId) + "</ListID>" +
                    "<OwnerID>0</OwnerID>" +
                    "</CustomerQueryRq>"
                );
                XmlNodeList custList = doc.SelectNodes("//CustomerRet");
                if (custList != null)
                {
                    foreach (XmlNode cust in custList)
                    {
                        XmlNodeList exts = cust.SelectNodes("DataExtRet");
                        if (exts != null)
                        {
                            foreach (XmlNode ext in exts)
                            {
                                string name = GetNodeText(ext, "DataExtName");
                                string val = GetNodeText(ext, "DataExtValue");
                                if (!string.IsNullOrEmpty(name))
                                {
                                    map[name] = val;
                                }
                            }
                        }
                    }
                }
            }
            catch { }

            return map;
        }

        static string FetchUomAbbreviation(QbXmlSession session, string uomListId)
        {
            if (string.IsNullOrEmpty(uomListId)) return "";
            try
            {
                XmlDocument doc = session.ProcessRequest(
                    "<UnitOfMeasureSetQueryRq>" +
                    "<ListID>" + EscapeXml(uomListId) + "</ListID>" +
                    "</UnitOfMeasureSetQueryRq>"
                );
                XmlNodeList list = doc.SelectNodes("//UnitOfMeasureSetRet");
                if (list != null)
                {
                    foreach (XmlNode uom in list)
                    {
                        string abbr = GetNodeText(uom, "BaseUnit/Abbreviation");
                        if (!string.IsNullOrEmpty(abbr)) return abbr;
                    }
                }
            }
            catch { }
            return "";
        }

        static List<InvoiceDataDto> QueryInvoices(QbXmlSession session, string refNumber)
        {
            XmlDocument doc = session.ProcessRequest(
                "<InvoiceQueryRq>" +
                "<RefNumber>" + EscapeXml(refNumber) + "</RefNumber>" +
                "<IncludeLineItems>true</IncludeLineItems>" +
                "<OwnerID>0</OwnerID>" +
                "</InvoiceQueryRq>"
            );

            var invoices = new List<InvoiceDataDto>();
            var uomCache = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

            XmlNodeList invList = doc.SelectNodes("//InvoiceRet");
            if (invList == null) return invoices;

            foreach (XmlNode inv in invList)
            {
                string foundRef = GetNodeText(inv, "RefNumber");
                if (!string.Equals(foundRef, refNumber, StringComparison.OrdinalIgnoreCase))
                    continue;

                string custListId = GetNodeText(inv, "CustomerRef/ListID");
                Dictionary<string, string> customFields = FetchCustomerCustomFields(session, custListId);

                XmlNodeList exts = inv.SelectNodes("DataExtRet");
                if (exts != null)
                {
                    foreach (XmlNode ext in exts)
                    {
                        string name = GetNodeText(ext, "DataExtName");
                        string val = GetNodeText(ext, "DataExtValue");
                        if (!string.IsNullOrEmpty(name))
                        {
                            customFields[name] = val;
                        }
                    }
                }

                double subtotal = GetNodeDouble(inv, "Subtotal");
                double salesTaxTotal = GetNodeDouble(inv, "SalesTaxTotal");
                double balanceRemaining = GetNodeDouble(inv, "BalanceRemaining");
                double totalAmount = subtotal + salesTaxTotal;
                double effectiveBalance = balanceRemaining > 0.0 ? balanceRemaining : totalAmount;

                string taxesName = GetNodeText(inv, "ItemSalesTaxRef/FullName");
                string salesrep = GetNodeText(inv, "SalesRepRef/FullName");

                string billAddrTag = inv.SelectSingleNode("BillAddressBlock") != null ? "BillAddressBlock" : "BillAddress";
                string shipAddrTag = inv.SelectSingleNode("ShipAddressBlock") != null ? "ShipAddressBlock" : "ShipAddress";

                var lineItems = new List<InvoiceLineItemDto>();
                XmlNodeList lines = inv.SelectNodes("InvoiceLineRet");
                if (lines != null)
                {
                    foreach (XmlNode line in lines)
                    {
                        string uomListId = GetNodeText(line, "OverrideUOMSetRef/ListID");
                        string finalUom = GetNodeText(line, "UnitOfMeasure");
                        if (!string.IsNullOrEmpty(uomListId))
                        {
                            string abbr;
                            if (!uomCache.TryGetValue(uomListId, out abbr))
                            {
                                abbr = FetchUomAbbreviation(session, uomListId);
                                uomCache[uomListId] = abbr;
                            }
                            if (!string.IsNullOrEmpty(abbr))
                            {
                                finalUom = abbr;
                            }
                        }

                        double lineAmt = GetNodeDouble(line, "Amount");
                        double lineRate = GetNodeDouble(line, "Rate");
                        double lineTaxAmt = GetNodeDouble(line, "TaxAmount");

                        lineItems.Add(new InvoiceLineItemDto
                        {
                            itemName = GetNodeText(line, "ItemRef/FullName"),
                            description = GetNodeText(line, "Desc"),
                            quantity = GetNodeDouble(line, "Quantity"),
                            unitOfMeasure = finalUom,
                            rate = lineRate,
                            amount = lineAmt,
                            totalAmount = effectiveBalance,
                            expirationDate = GetNodeText(line, "Other1"),
                            skuCode = GetNodeText(line, "Other2"),
                            tax = GetNodeText(line, "SalesTaxCodeRef/FullName"),
                            taxesName = taxesName,
                            salesTaxTotal = lineTaxAmt > 0.0 ? lineTaxAmt : salesTaxTotal,
                            salesrep = salesrep,
                            serviceDate = FormatQbDate(GetNodeText(line, "ServiceDate"))
                        });
                    }
                }

                invoices.Add(new InvoiceDataDto
                {
                    refNumber = foundRef,
                    customerName = GetNodeText(inv, "CustomerRef/FullName"),
                    poNumber = GetNodeText(inv, "PONumber"),
                    terms = GetNodeText(inv, "TermsRef/FullName"),
                    salesrep = salesrep,
                    taxesName = taxesName,
                    txnDate = FormatQbDate(GetNodeText(inv, "TxnDate")),
                    dueDate = FormatQbDate(GetNodeText(inv, "DueDate")),
                    subtotal = subtotal,
                    salesTaxTotal = salesTaxTotal,
                    totalAmount = totalAmount,
                    balanceRemaining = effectiveBalance,
                    billAddress1 = GetNodeText(inv, billAddrTag + "/Addr1"),
                    billAddress2 = GetNodeText(inv, billAddrTag + "/Addr2"),
                    billAddress3 = GetNodeText(inv, billAddrTag + "/Addr3"),
                    billAddress4 = GetNodeText(inv, billAddrTag + "/Addr4"),
                    billAddress5 = GetNodeText(inv, billAddrTag + "/Addr5"),
                    shipAddress1 = GetNodeText(inv, shipAddrTag + "/Addr1"),
                    shipAddress2 = GetNodeText(inv, shipAddrTag + "/Addr2"),
                    shipAddress3 = GetNodeText(inv, shipAddrTag + "/Addr3"),
                    shipAddress4 = GetNodeText(inv, shipAddrTag + "/Addr4"),
                    shipAddress5 = GetNodeText(inv, shipAddrTag + "/Addr5"),
                    tinNo = LookupCustomField(customFields, "TIN", "CustomFieldTIN", "TINNO"),
                    pwdNo = LookupCustomField(customFields, "PWDNO", "PWD NO", "CustomFieldPWDNO"),
                    drNo = LookupCustomField(customFields, "DRNO", "DR NO", "CustomFieldDRNO"),
                    jobOrderNo = LookupCustomField(customFields, "JOBORDERNO", "JOB ORDER NO", "CustomFieldJOBORDERNO"),
                    soNumber = LookupCustomField(customFields, "SONO", "SO NO", "CustomFieldSONO"),
                    businessStyle = LookupCustomField(customFields, "BUSINESSSTYLE", "BUSINESS STYLE", "CustomFieldBUSINESSSTYLE"),
                    storeCode = LookupCustomField(customFields, "STORECODE", "STORE CODE", "CustomFieldSTORECODE"),
                    attention = LookupCustomField(customFields, "ATTENTION", "CustomFieldATTENTION"),
                    customFields = customFields,
                    lineItems = lineItems
                });
            }

            return invoices;
        }

        static List<InvoiceDataDto> QuerySalesOrders(QbXmlSession session, string refNumber)
        {
            XmlDocument doc = session.ProcessRequest(
                "<SalesOrderQueryRq>" +
                "<RefNumber>" + EscapeXml(refNumber) + "</RefNumber>" +
                "<IncludeLineItems>true</IncludeLineItems>" +
                "<OwnerID>0</OwnerID>" +
                "</SalesOrderQueryRq>"
            );

            var orders = new List<InvoiceDataDto>();
            var uomCache = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

            XmlNodeList soList = doc.SelectNodes("//SalesOrderRet");
            if (soList == null) return orders;

            foreach (XmlNode so in soList)
            {
                string foundRef = GetNodeText(so, "RefNumber");
                if (!string.Equals(foundRef, refNumber, StringComparison.OrdinalIgnoreCase))
                    continue;

                var customFields = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                XmlNodeList exts = so.SelectNodes("DataExtRet");
                if (exts != null)
                {
                    foreach (XmlNode ext in exts)
                    {
                        string name = GetNodeText(ext, "DataExtName");
                        string val = GetNodeText(ext, "DataExtValue");
                        if (!string.IsNullOrEmpty(name))
                        {
                            customFields[name] = val;
                        }
                    }
                }

                double subtotal = GetNodeDouble(so, "Subtotal");
                double totalAmount = GetNodeDouble(so, "TotalAmount");
                string shipAddrTag = so.SelectSingleNode("ShipAddressBlock") != null ? "ShipAddressBlock" : "ShipAddress";

                var lineItems = new List<InvoiceLineItemDto>();
                XmlNodeList lines = so.SelectNodes("SalesOrderLineRet");
                if (lines != null)
                {
                    foreach (XmlNode line in lines)
                    {
                        string uomListId = GetNodeText(line, "OverrideUOMSetRef/ListID");
                        string finalUom = GetNodeText(line, "UnitOfMeasure");
                        if (!string.IsNullOrEmpty(uomListId))
                        {
                            string abbr;
                            if (!uomCache.TryGetValue(uomListId, out abbr))
                            {
                                abbr = FetchUomAbbreviation(session, uomListId);
                                uomCache[uomListId] = abbr;
                            }
                            if (!string.IsNullOrEmpty(abbr))
                            {
                                finalUom = abbr;
                            }
                        }

                        lineItems.Add(new InvoiceLineItemDto
                        {
                            itemName = GetNodeText(line, "ItemRef/FullName"),
                            description = GetNodeText(line, "Desc"),
                            quantity = GetNodeDouble(line, "Quantity"),
                            unitOfMeasure = finalUom,
                            rate = GetNodeDouble(line, "Rate"),
                            amount = GetNodeDouble(line, "Amount"),
                            totalAmount = totalAmount,
                            skuCode = GetNodeText(line, "Other1"),
                            expirationDate = GetNodeText(line, "Other2")
                        });
                    }
                }

                orders.Add(new InvoiceDataDto
                {
                    refNumber = foundRef,
                    customerName = GetNodeText(so, "CustomerRef/FullName"),
                    txnDate = FormatQbDate(GetNodeText(so, "TxnDate")),
                    dueDate = FormatQbDate(GetNodeText(so, "DueDate")),
                    subtotal = subtotal,
                    totalAmount = totalAmount,
                    balanceRemaining = totalAmount,
                    terms = GetNodeText(so, "TermsRef/FullName"),
                    poNumber = GetNodeText(so, "PONumber"),
                    shipAddress1 = GetNodeText(so, shipAddrTag + "/Addr1"),
                    shipAddress2 = GetNodeText(so, shipAddrTag + "/Addr2"),
                    shipAddress3 = GetNodeText(so, shipAddrTag + "/Addr3"),
                    shipAddress4 = GetNodeText(so, shipAddrTag + "/Addr4"),
                    shipAddress5 = GetNodeText(so, shipAddrTag + "/Addr5"),
                    tinNo = LookupCustomField(customFields, "TIN"),
                    businessStyle = LookupCustomField(customFields, "BUSINESS STYLE", "BUSINESSSTYLE"),
                    storeCode = LookupCustomField(customFields, "STORE CODE", "STORECODE"),
                    customFields = customFields,
                    lineItems = lineItems
                });
            }

            return orders;
        }

        static List<TransferInventoryDto> QueryTransfers(QbXmlSession session, string refNumber)
        {
            XmlDocument doc = session.ProcessRequest(
                "<TransferInventoryQueryRq>" +
                "<RefNumber>" + EscapeXml(refNumber) + "</RefNumber>" +
                "<IncludeLineItems>true</IncludeLineItems>" +
                "</TransferInventoryQueryRq>"
            );

            var transfers = new List<TransferInventoryDto>();
            XmlNodeList tiList = doc.SelectNodes("//TransferInventoryRet");
            if (tiList == null) return transfers;

            foreach (XmlNode ti in tiList)
            {
                string foundRef = GetNodeText(ti, "RefNumber");
                if (!string.Equals(foundRef, refNumber, StringComparison.OrdinalIgnoreCase))
                    continue;

                string siteListId = GetNodeText(ti, "ToInventorySiteRef/ListID");
                var lines = new List<TransferInventoryLineDto>();

                XmlNodeList lineNodes = ti.SelectNodes("TransferInventoryLineRet");
                if (lineNodes != null)
                {
                    foreach (XmlNode lb in lineNodes)
                    {
                        lines.Add(new TransferInventoryLineDto
                        {
                            itemRefListId = GetNodeText(lb, "ItemRef/ListID"),
                            quantityTransfer = GetNodeDouble(lb, "QuantityTransferred"),
                            siteListId = siteListId
                        });
                    }
                }

                transfers.Add(new TransferInventoryDto
                {
                    txnId = GetNodeText(ti, "TxnID"),
                    refNumber = foundRef,
                    txnDate = FormatQbDate(GetNodeText(ti, "TxnDate")),
                    lines = lines
                });
            }

            foreach (TransferInventoryDto tr in transfers)
            {
                foreach (TransferInventoryLineDto line in tr.lines)
                {
                    if (!string.IsNullOrEmpty(line.itemRefListId))
                    {
                        try
                        {
                            XmlDocument itemDoc = session.ProcessRequest(
                                "<ItemInventoryQueryRq><ListID>" + EscapeXml(line.itemRefListId) + "</ListID></ItemInventoryQueryRq>"
                            );
                            XmlNode itemNode = itemDoc.SelectSingleNode("//ItemInventoryRet");
                            if (itemNode != null)
                            {
                                line.salesPrice = GetNodeDouble(itemNode, "SalesPrice");
                                line.itemDescription = GetNodeText(itemNode, "SalesDesc");
                                line.averageCost = GetNodeDouble(itemNode, "AverageCost");
                                line.amount = line.quantityTransfer * line.averageCost;

                                string uomId = GetNodeText(itemNode, "UnitOfMeasureSetRef/ListID");
                                if (!string.IsNullOrEmpty(uomId))
                                {
                                    XmlDocument uomDoc = session.ProcessRequest(
                                        "<UnitOfMeasureSetQueryRq><ListID>" + EscapeXml(uomId) + "</ListID></UnitOfMeasureSetQueryRq>"
                                    );
                                    XmlNode uomNode = uomDoc.SelectSingleNode("//UnitOfMeasureSetRet");
                                    if (uomNode != null)
                                    {
                                        line.baseUnitName = GetNodeText(uomNode, "BaseUnit/Name");
                                    }
                                }
                            }
                        }
                        catch { }
                    }

                    if (!string.IsNullOrEmpty(line.siteListId))
                    {
                        try
                        {
                            XmlDocument siteDoc = session.ProcessRequest(
                                "<InventorySiteQueryRq><ListID>" + EscapeXml(line.siteListId) + "</ListID></InventorySiteQueryRq>"
                            );
                            XmlNode siteNode = siteDoc.SelectSingleNode("//InventorySiteRet");
                            if (siteNode != null)
                            {
                                line.siteName = GetNodeText(siteNode, "Name");
                                line.siteDescription = GetNodeText(siteNode, "SiteDesc");
                                string addrTag = siteNode.SelectSingleNode("SiteAddressBlock") != null ? "SiteAddressBlock" : "SiteAddress";
                                line.siteAddr1 = GetNodeText(siteNode, addrTag + "/Addr1");
                                line.siteAddr2 = GetNodeText(siteNode, addrTag + "/Addr2");
                                line.siteAddr3 = GetNodeText(siteNode, addrTag + "/Addr3");
                                line.siteAddr4 = GetNodeText(siteNode, addrTag + "/Addr4");
                                line.siteAddr5 = GetNodeText(siteNode, addrTag + "/Addr5");
                            }
                        }
                        catch { }
                    }
                }
            }

            return transfers;
        }

        static string EscapeJson(string s)
        {
            if (string.IsNullOrEmpty(s)) return "";
            StringBuilder sb = new StringBuilder(s.Length + 8);
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                switch (c)
                {
                    case '\\': sb.Append("\\\\"); break;
                    case '"': sb.Append("\\\""); break;
                    case '\r': sb.Append("\\r"); break;
                    case '\n': sb.Append("\\n"); break;
                    case '\t': sb.Append("\\t"); break;
                    case '\b': sb.Append("\\b"); break;
                    case '\f': sb.Append("\\f"); break;
                    default:
                        if (c < 0x20)
                            sb.AppendFormat("\\u{0:X4}", (int)c);
                        else
                            sb.Append(c);
                        break;
                }
            }
            return sb.ToString();
        }

        static string FormatNum(double v)
        {
            if (double.IsNaN(v) || double.IsInfinity(v)) return "0";
            return v.ToString("R", CultureInfo.InvariantCulture);
        }

        static void PrintJson(BridgeResponse r)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append("{");
            sb.AppendFormat("\"success\":{0},", r.success ? "true" : "false");
            sb.AppendFormat("\"error\":\"{0}\",", EscapeJson(r.error));

            sb.Append("\"invoices\":[");
            for (int i = 0; i < r.invoices.Count; i++)
            {
                var inv = r.invoices[i];
                if (i > 0) sb.Append(",");
                sb.Append("{");
                sb.AppendFormat("\"refNumber\":\"{0}\",", EscapeJson(inv.refNumber));
                sb.AppendFormat("\"tinNo\":\"{0}\",", EscapeJson(inv.tinNo));
                sb.AppendFormat("\"customerName\":\"{0}\",", EscapeJson(inv.customerName));
                sb.AppendFormat("\"poNumber\":\"{0}\",", EscapeJson(inv.poNumber));
                sb.AppendFormat("\"drNo\":\"{0}\",", EscapeJson(inv.drNo));
                sb.AppendFormat("\"pwdNo\":\"{0}\",", EscapeJson(inv.pwdNo));
                sb.AppendFormat("\"soNumber\":\"{0}\",", EscapeJson(inv.soNumber));
                sb.AppendFormat("\"businessStyle\":\"{0}\",", EscapeJson(inv.businessStyle));
                sb.AppendFormat("\"storeCode\":\"{0}\",", EscapeJson(inv.storeCode));
                sb.AppendFormat("\"jobOrderNo\":\"{0}\",", EscapeJson(inv.jobOrderNo));
                sb.AppendFormat("\"attention\":\"{0}\",", EscapeJson(inv.attention));
                sb.AppendFormat("\"billAddress1\":\"{0}\",", EscapeJson(inv.billAddress1));
                sb.AppendFormat("\"billAddress2\":\"{0}\",", EscapeJson(inv.billAddress2));
                sb.AppendFormat("\"billAddress3\":\"{0}\",", EscapeJson(inv.billAddress3));
                sb.AppendFormat("\"billAddress4\":\"{0}\",", EscapeJson(inv.billAddress4));
                sb.AppendFormat("\"billAddress5\":\"{0}\",", EscapeJson(inv.billAddress5));
                sb.AppendFormat("\"shipAddress1\":\"{0}\",", EscapeJson(inv.shipAddress1));
                sb.AppendFormat("\"shipAddress2\":\"{0}\",", EscapeJson(inv.shipAddress2));
                sb.AppendFormat("\"shipAddress3\":\"{0}\",", EscapeJson(inv.shipAddress3));
                sb.AppendFormat("\"shipAddress4\":\"{0}\",", EscapeJson(inv.shipAddress4));
                sb.AppendFormat("\"shipAddress5\":\"{0}\",", EscapeJson(inv.shipAddress5));
                sb.AppendFormat("\"txnDate\":\"{0}\",", EscapeJson(inv.txnDate));
                sb.AppendFormat("\"dueDate\":\"{0}\",", EscapeJson(inv.dueDate));
                sb.AppendFormat("\"terms\":\"{0}\",", EscapeJson(inv.terms));
                sb.AppendFormat("\"salesrep\":\"{0}\",", EscapeJson(inv.salesrep));
                sb.AppendFormat("\"taxesName\":\"{0}\",", EscapeJson(inv.taxesName));
                sb.AppendFormat("\"subtotal\":{0},", FormatNum(inv.subtotal));
                sb.AppendFormat("\"salesTaxTotal\":{0},", FormatNum(inv.salesTaxTotal));
                sb.AppendFormat("\"totalAmount\":{0},", FormatNum(inv.totalAmount));
                sb.AppendFormat("\"balanceRemaining\":{0},", FormatNum(inv.balanceRemaining));

                sb.Append("\"lineItems\":[");
                for (int j = 0; j < inv.lineItems.Count; j++)
                {
                    var li = inv.lineItems[j];
                    if (j > 0) sb.Append(",");
                    sb.Append("{");
                    sb.AppendFormat("\"quantity\":{0},", FormatNum(li.quantity));
                    sb.AppendFormat("\"description\":\"{0}\",", EscapeJson(li.description));
                    sb.AppendFormat("\"salesrep\":\"{0}\",", EscapeJson(li.salesrep));
                    sb.AppendFormat("\"itemName\":\"{0}\",", EscapeJson(li.itemName));
                    sb.AppendFormat("\"tax\":\"{0}\",", EscapeJson(li.tax));
                    sb.AppendFormat("\"unitOfMeasure\":\"{0}\",", EscapeJson(li.unitOfMeasure));
                    sb.AppendFormat("\"expirationDate\":\"{0}\",", EscapeJson(li.expirationDate));
                    sb.AppendFormat("\"skuCode\":\"{0}\",", EscapeJson(li.skuCode));
                    sb.AppendFormat("\"taxesName\":\"{0}\",", EscapeJson(li.taxesName));
                    sb.AppendFormat("\"rate\":{0},", FormatNum(li.rate));
                    sb.AppendFormat("\"amount\":{0},", FormatNum(li.amount));
                    sb.AppendFormat("\"totalAmount\":{0},", FormatNum(li.totalAmount));
                    sb.AppendFormat("\"salesTaxTotal\":{0},", FormatNum(li.salesTaxTotal));
                    sb.AppendFormat("\"serviceDate\":\"{0}\"", EscapeJson(li.serviceDate));
                    sb.Append("}");
                }
                sb.Append("],");

                sb.Append("\"customFields\":{");
                int cfIdx = 0;
                foreach (KeyValuePair<string, string> kv in inv.customFields)
                {
                    if (cfIdx > 0) sb.Append(",");
                    sb.AppendFormat("\"{0}\":\"{1}\"", EscapeJson(kv.Key), EscapeJson(kv.Value));
                    cfIdx++;
                }
                sb.Append("}}");
            }
            sb.Append("],");

            sb.Append("\"transfers\":[");
            for (int i = 0; i < r.transfers.Count; i++)
            {
                var tr = r.transfers[i];
                if (i > 0) sb.Append(",");
                sb.Append("{");
                sb.AppendFormat("\"txnId\":\"{0}\",", EscapeJson(tr.txnId));
                sb.AppendFormat("\"refNumber\":\"{0}\",", EscapeJson(tr.refNumber));
                sb.AppendFormat("\"txnDate\":\"{0}\",", EscapeJson(tr.txnDate));
                sb.Append("\"lines\":[");
                for (int j = 0; j < tr.lines.Count; j++)
                {
                    var ln = tr.lines[j];
                    if (j > 0) sb.Append(",");
                    sb.Append("{");
                    sb.AppendFormat("\"itemRefListId\":\"{0}\",", EscapeJson(ln.itemRefListId));
                    sb.AppendFormat("\"quantityTransfer\":{0},", FormatNum(ln.quantityTransfer));
                    sb.AppendFormat("\"salesPrice\":{0},", FormatNum(ln.salesPrice));
                    sb.AppendFormat("\"itemDescription\":\"{0}\",", EscapeJson(ln.itemDescription));
                    sb.AppendFormat("\"baseUnitName\":\"{0}\",", EscapeJson(ln.baseUnitName));
                    sb.AppendFormat("\"averageCost\":{0},", FormatNum(ln.averageCost));
                    sb.AppendFormat("\"amount\":{0},", FormatNum(ln.amount));
                    sb.AppendFormat("\"siteListId\":\"{0}\",", EscapeJson(ln.siteListId));
                    sb.AppendFormat("\"siteName\":\"{0}\",", EscapeJson(ln.siteName));
                    sb.AppendFormat("\"siteDescription\":\"{0}\",", EscapeJson(ln.siteDescription));
                    sb.AppendFormat("\"siteAddr1\":\"{0}\",", EscapeJson(ln.siteAddr1));
                    sb.AppendFormat("\"siteAddr2\":\"{0}\",", EscapeJson(ln.siteAddr2));
                    sb.AppendFormat("\"siteAddr3\":\"{0}\",", EscapeJson(ln.siteAddr3));
                    sb.AppendFormat("\"siteAddr4\":\"{0}\",", EscapeJson(ln.siteAddr4));
                    sb.AppendFormat("\"siteAddr5\":\"{0}\",", EscapeJson(ln.siteAddr5));
                    sb.AppendFormat("\"expirationDate\":\"{0}\"", EscapeJson(ln.expirationDate));
                    sb.Append("}");
                }
                sb.Append("]}");
            }
            sb.Append("]}");

            Console.WriteLine(sb.ToString());
        }
    }
}
